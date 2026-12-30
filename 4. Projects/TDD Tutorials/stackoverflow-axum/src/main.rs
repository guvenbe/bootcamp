use std::sync::Arc;

use sqlx::postgres::PgPoolOptions;

mod api;
mod models;
mod persistence;
#[cfg(test)]
mod test_support;

use api::{app, AppState};
use persistence::{answers_dao::AnswersDaoImpl, questions_dao::QuestionsDaoImpl};

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok(); // before the logger, which reads RUST_LOG
    pretty_env_logger::init();

    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set.");
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&url)
        .await
        .expect("Failed to create Postgres connection pool!");

    let state = AppState {
        questions_dao: Arc::new(QuestionsDaoImpl::new(pool.clone())),
        answers_dao: Arc::new(AnswersDaoImpl::new(pool)),
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8000")
        .await
        .expect("Failed to bind port 8000!");
    log::info!("listening on http://127.0.0.1:8000");
    axum::serve(listener, app(state)).await.unwrap();
}
