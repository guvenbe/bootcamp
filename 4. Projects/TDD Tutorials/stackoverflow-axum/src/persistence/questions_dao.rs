use async_trait::async_trait;
use sqlx::PgPool;

use super::parse_uuid;
use crate::models::{DBError, Question, QuestionDetail};

#[async_trait]
pub trait QuestionsDao: Send + Sync {
    async fn create_question(&self, question: Question) -> Result<QuestionDetail, DBError>;
    async fn delete_question(&self, question_uuid: String) -> Result<(), DBError>;
    async fn get_questions(&self) -> Result<Vec<QuestionDetail>, DBError>;
}

pub struct QuestionsDaoImpl {
    db: PgPool,
}

impl QuestionsDaoImpl {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

#[async_trait]
impl QuestionsDao for QuestionsDaoImpl {
    async fn create_question(&self, question: Question) -> Result<QuestionDetail, DBError> {
        let record = sqlx::query!(
            "INSERT INTO questions (title, description) VALUES ($1, $2) RETURNING *",
            question.title,
            question.description
        )
        .fetch_one(&self.db)
        .await?;

        Ok(QuestionDetail {
            question_uuid: record.question_uuid.to_string(),
            title: record.title,
            description: record.description,
            created_at: record.created_at.to_string(),
        })
    }

    async fn delete_question(&self, question_uuid: String) -> Result<(), DBError> {
        let uuid = parse_uuid(&question_uuid)?;
        sqlx::query!("DELETE FROM questions WHERE question_uuid = $1", uuid)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    async fn get_questions(&self) -> Result<Vec<QuestionDetail>, DBError> {
        let records = sqlx::query!("SELECT * FROM questions ORDER BY created_at")
            .fetch_all(&self.db)
            .await?;

        Ok(records
            .into_iter()
            .map(|r| QuestionDetail {
                question_uuid: r.question_uuid.to_string(),
                title: r.title,
                description: r.description,
                created_at: r.created_at.to_string(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question { title: "title".to_owned(), description: "description".to_owned() }
    }

    #[sqlx::test]
    async fn created_question_should_be_listed(pool: PgPool) {
        let dao = QuestionsDaoImpl::new(pool);

        let created = dao.create_question(question()).await.unwrap();

        assert_eq!(created.title, "title");
        assert_eq!(dao.get_questions().await.unwrap(), vec![created]);
    }

    #[sqlx::test]
    async fn deleted_question_should_be_gone(pool: PgPool) {
        let dao = QuestionsDaoImpl::new(pool);
        let created = dao.create_question(question()).await.unwrap();

        dao.delete_question(created.question_uuid).await.unwrap();

        assert!(dao.get_questions().await.unwrap().is_empty());
    }

    #[sqlx::test]
    async fn malformed_uuid_should_be_reported(pool: PgPool) {
        let result = QuestionsDaoImpl::new(pool).delete_question("malformed".to_owned()).await;
        assert!(matches!(result, Err(DBError::InvalidUUID(_))));
    }

    #[sqlx::test]
    async fn database_failure_should_be_reported(pool: PgPool) {
        let dao = QuestionsDaoImpl::new(pool.clone());
        pool.close().await;
        assert!(matches!(dao.get_questions().await, Err(DBError::Other(_))));
        assert!(matches!(dao.create_question(question()).await, Err(DBError::Other(_))));
    }
}
