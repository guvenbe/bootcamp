use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::json;

use crate::{
    changes::{Changes, NewItem},
    db::JiraDatabase,
    error::JiraError,
    models::{Epic, Story},
    queries::{Filter, WithId},
};

type Db = State<Arc<JiraDatabase>>;
type Reply<T> = Result<Json<T>, JiraError>;
type Created<T> = Result<(StatusCode, Json<T>), JiraError>;

pub fn router(db: Arc<JiraDatabase>) -> Router {
    Router::new()
        .route("/epics", get(list_epics).post(add_epic))
        .route("/epics/:id", get(show_epic).patch(edit_epic).delete(remove_epic))
        .route("/epics/:id/stories", get(list_stories).post(add_story))
        .route("/stories/:id", get(show_story).patch(edit_story).delete(remove_story))
        .with_state(db)
}

pub async fn serve(db: JiraDatabase, addr: SocketAddr) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Listening on http://{} (Ctrl+C to stop)", listener.local_addr()?);
    axum::serve(listener, router(Arc::new(db)))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

impl IntoResponse for JiraError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Storage(cause) => {
                eprintln!("storage error: {cause:#}");
                let body = Json(json!({ "error": "internal error" }));
                return (StatusCode::INTERNAL_SERVER_ERROR, body).into_response();
            }
        };
        (status, Json(json!({ "error": self.to_string() }))).into_response()
    }
}

/// Runs file access on a thread where waiting is allowed.
async fn blocking<T: Send + 'static>(
    db: Arc<JiraDatabase>,
    work: impl FnOnce(&JiraDatabase) -> Result<T, JiraError> + Send + 'static,
) -> Result<T, JiraError> {
    tokio::task::spawn_blocking(move || work(&db))
        .await
        .map_err(|error| JiraError::Storage(error.into()))?
}

async fn list_epics(State(db): Db, Query(filter): Query<Filter>) -> Reply<Vec<WithId<Epic>>> {
    blocking(db, move |db| db.epics(&filter)).await.map(Json)
}

async fn add_epic(State(db): Db, Json(new): Json<NewItem>) -> Created<WithId<Epic>> {
    let epic = blocking(db, |db| db.add_epic(new)).await?;
    Ok((StatusCode::CREATED, Json(epic)))
}

async fn show_epic(State(db): Db, Path(id): Path<u32>) -> Reply<WithId<Epic>> {
    blocking(db, move |db| db.epic(id)).await.map(Json)
}

async fn edit_epic(
    State(db): Db,
    Path(id): Path<u32>,
    Json(changes): Json<Changes>,
) -> Reply<WithId<Epic>> {
    blocking(db, move |db| db.edit_epic(id, changes)).await.map(Json)
}

async fn remove_epic(State(db): Db, Path(id): Path<u32>) -> Result<StatusCode, JiraError> {
    blocking(db, move |db| db.delete_epic(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_stories(
    State(db): Db,
    Path(epic_id): Path<u32>,
    Query(filter): Query<Filter>,
) -> Reply<Vec<WithId<Story>>> {
    blocking(db, move |db| db.stories(epic_id, &filter)).await.map(Json)
}

async fn add_story(
    State(db): Db,
    Path(epic_id): Path<u32>,
    Json(new): Json<NewItem>,
) -> Created<WithId<Story>> {
    let story = blocking(db, move |db| db.add_story(epic_id, new)).await?;
    Ok((StatusCode::CREATED, Json(story)))
}

async fn show_story(State(db): Db, Path(id): Path<u32>) -> Reply<WithId<Story>> {
    blocking(db, move |db| db.story(id)).await.map(Json)
}

async fn edit_story(
    State(db): Db,
    Path(id): Path<u32>,
    Json(changes): Json<Changes>,
) -> Reply<WithId<Story>> {
    blocking(db, move |db| db.edit_story(id, changes)).await.map(Json)
}

async fn remove_story(State(db): Db, Path(id): Path<u32>) -> Result<StatusCode, JiraError> {
    blocking(db, move |db| db.remove_story(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::*;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    async fn send(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    fn app() -> Router {
        router(Arc::new(mock_jira()))
    }

    #[tokio::test]
    async fn epics_should_be_created_read_changed_and_deleted() {
        let app = app();

        let new = json!({ "name": "Launch", "priority": "High" });
        let (status, epic) = send(&app, "POST", "/epics", new).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(epic["id"], 1);
        assert_eq!(epic["status"], "Open");

        let change = json!({ "status": "InProgress" });
        let (status, epic) = send(&app, "PATCH", "/epics/1", change).await;
        assert_eq!((status, &epic["name"]), (StatusCode::OK, &json!("Launch")));
        assert_eq!(send(&app, "GET", "/epics/1", Value::Null).await, (StatusCode::OK, epic));

        let (status, _) = send(&app, "DELETE", "/epics/1", Value::Null).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, error) = send(&app, "GET", "/epics/1", Value::Null).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(error, json!({ "error": "epic 1 does not exist" }));
    }

    #[tokio::test]
    async fn stories_should_live_under_their_epic() {
        let app = app();
        send(&app, "POST", "/epics", json!({ "name": "Launch" })).await;

        let new = json!({ "name": "Poster" });
        let (status, story) = send(&app, "POST", "/epics/1/stories", new.clone()).await;
        assert_eq!((status, &story["id"]), (StatusCode::CREATED, &json!(2)));
        let (_, stories) = send(&app, "GET", "/epics/1/stories", Value::Null).await;
        assert_eq!(stories, json!([story]));

        let change = json!({ "priority": "Low" });
        assert_eq!(send(&app, "PATCH", "/stories/2", change).await.1["priority"], "Low");
        assert_eq!(send(&app, "GET", "/stories/2", Value::Null).await.0, StatusCode::OK);
        assert_eq!(send(&app, "DELETE", "/stories/2", Value::Null).await.0, StatusCode::NO_CONTENT);
        assert_eq!(send(&app, "DELETE", "/stories/2", Value::Null).await.0, StatusCode::NOT_FOUND);
        assert_eq!(send(&app, "POST", "/epics/9/stories", new).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_query_string_should_filter() {
        let app = app();
        send(&app, "POST", "/epics", json!({ "name": "Login", "priority": "High" })).await;
        send(&app, "POST", "/epics", json!({ "name": "Billing" })).await;

        let (_, all) = send(&app, "GET", "/epics", Value::Null).await;
        let (_, high) = send(&app, "GET", "/epics?priority=High&search=log", Value::Null).await;
        let (status, _) = send(&app, "GET", "/epics?colour=red", Value::Null).await;

        assert_eq!(all.as_array().unwrap().len(), 2);
        assert_eq!(high.as_array().unwrap().len(), 1);
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn invalid_bodies_should_be_refused() {
        let app = app();
        for body in [json!({ "name": " " }), json!({}), json!({ "name": "x", "prority": "Low" })] {
            let (status, _) = send(&app, "POST", "/epics", body.clone()).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        }
    }

    #[tokio::test]
    async fn storage_details_should_stay_on_the_server() {
        let app = router(Arc::new(JiraDatabase::new("/secret/place/db.json".to_owned())));
        let (status, error) = send(&app, "GET", "/epics", Value::Null).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(error, json!({ "error": "internal error" }));
    }
}
