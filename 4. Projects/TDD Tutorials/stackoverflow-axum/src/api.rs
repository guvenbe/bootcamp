use std::sync::Arc;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};

use crate::{
    models::*,
    persistence::{answers_dao::AnswersDao, questions_dao::QuestionsDao},
};

#[derive(Clone)]
pub struct AppState {
    pub questions_dao: Arc<dyn QuestionsDao>,
    pub answers_dao: Arc<dyn AnswersDao>,
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/question", post(create_question).delete(delete_question))
        .route("/questions", get(read_questions))
        .route("/answer", post(create_answer).delete(delete_answer))
        .route("/answers", get(read_answers))
        .with_state(state)
}

#[derive(Debug, PartialEq)]
pub enum HandlerError {
    BadRequest(String),
    InternalError,
}

impl From<DBError> for HandlerError {
    fn from(error: DBError) -> Self {
        match error {
            DBError::InvalidUUID(_) => Self::BadRequest(error.to_string()),
            DBError::Other(source) => {
                log::error!("{source:?}"); // details go to the log, not to the client
                Self::InternalError
            }
        }
    }
}

impl IntoResponse for HandlerError {
    fn into_response(self) -> Response {
        match self {
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message).into_response(),
            Self::InternalError => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Something went wrong! Please try again.",
            )
                .into_response(),
        }
    }
}

async fn create_question(
    State(state): State<AppState>,
    Json(question): Json<Question>,
) -> Result<Json<QuestionDetail>, HandlerError> {
    Ok(Json(state.questions_dao.create_question(question).await?))
}

async fn read_questions(
    State(state): State<AppState>,
) -> Result<Json<Vec<QuestionDetail>>, HandlerError> {
    Ok(Json(state.questions_dao.get_questions().await?))
}

async fn delete_question(
    State(state): State<AppState>,
    Json(id): Json<QuestionId>,
) -> Result<(), HandlerError> {
    state.questions_dao.delete_question(id.question_uuid).await?;
    Ok(())
}

async fn create_answer(
    State(state): State<AppState>,
    Json(answer): Json<Answer>,
) -> Result<Json<AnswerDetail>, HandlerError> {
    Ok(Json(state.answers_dao.create_answer(answer).await?))
}

async fn read_answers(
    State(state): State<AppState>,
    Json(id): Json<QuestionId>,
) -> Result<Json<Vec<AnswerDetail>>, HandlerError> {
    Ok(Json(state.answers_dao.get_answers(id.question_uuid).await?))
}

async fn delete_answer(
    State(state): State<AppState>,
    Json(id): Json<AnswerId>,
) -> Result<(), HandlerError> {
    state.answers_dao.delete_answer(id.answer_uuid).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeDao;
    use axum::{
        body::Body,
        http::{header::CONTENT_TYPE, Request},
    };
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    fn app_with(dao: FakeDao) -> Router {
        let dao = Arc::new(dao);
        app(AppState { questions_dao: dao.clone(), answers_dao: dao })
    }

    async fn send(app: &Router, method: &str, uri: &str, body: Value) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn parse(body: &str) -> Value {
        serde_json::from_str(body).unwrap()
    }

    #[tokio::test]
    async fn questions_should_be_created_listed_and_deleted() {
        let app = app_with(FakeDao::default());

        let new = json!({ "title": "T", "description": "D" });
        let (status, body) = send(&app, "POST", "/question", new).await;
        assert_eq!(status, StatusCode::OK);
        let created = parse(&body);
        assert_eq!(created["title"], "T");

        let (_, body) = send(&app, "GET", "/questions", Value::Null).await;
        assert_eq!(parse(&body), json!([created]));

        let id = json!({ "question_uuid": created["question_uuid"] });
        let (status, body) = send(&app, "DELETE", "/question", id).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, ""));

        let (_, body) = send(&app, "GET", "/questions", Value::Null).await;
        assert_eq!(parse(&body), json!([]));
    }

    #[tokio::test]
    async fn answers_should_be_created_listed_and_deleted() {
        let app = app_with(FakeDao::default());
        let question = json!({ "question_uuid": "a22abcd2-22ab-2222-a22b-2abc2a2b22cc" });

        let new = json!({ "question_uuid": question["question_uuid"], "content": "C" });
        let (status, body) = send(&app, "POST", "/answer", new).await;
        assert_eq!(status, StatusCode::OK);
        let created = parse(&body);

        let (_, body) = send(&app, "GET", "/answers", question.clone()).await;
        assert_eq!(parse(&body), json!([created]));

        let id = json!({ "answer_uuid": created["answer_uuid"] });
        assert_eq!(send(&app, "DELETE", "/answer", id).await.0, StatusCode::OK);

        let (_, body) = send(&app, "GET", "/answers", question).await;
        assert_eq!(parse(&body), json!([]));
    }

    #[tokio::test]
    async fn malformed_ids_should_be_bad_requests() {
        let app = app_with(FakeDao::default());
        let body = json!({ "question_uuid": "x", "answer_uuid": "x", "content": "C" });

        for (method, uri) in [
            ("DELETE", "/question"),
            ("POST", "/answer"),
            ("GET", "/answers"),
            ("DELETE", "/answer"),
        ] {
            let (status, _) = send(&app, method, uri, body.clone()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn database_errors_should_not_leak_details() {
        let app = app_with(FakeDao::broken());
        let (status, body) = send(&app, "GET", "/questions", Value::Null).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, "Something went wrong! Please try again.");
    }

    #[tokio::test]
    async fn missing_fields_should_be_unprocessable() {
        let app = app_with(FakeDao::default());
        let (status, _) = send(&app, "POST", "/question", json!({ "title": "T" })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}
