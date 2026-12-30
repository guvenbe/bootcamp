use async_trait::async_trait;
use sqlx::PgPool;

use super::parse_uuid;
use crate::models::{Answer, AnswerDetail, DBError};

#[async_trait]
pub trait AnswersDao: Send + Sync {
    async fn create_answer(&self, answer: Answer) -> Result<AnswerDetail, DBError>;
    /// Returns the id of the question the answer belonged to, if the answer existed.
    async fn delete_answer(&self, answer_uuid: String) -> Result<Option<String>, DBError>;
    async fn get_answers(&self, question_uuid: String) -> Result<Vec<AnswerDetail>, DBError>;
}

pub struct AnswersDaoImpl {
    db: PgPool,
}

impl AnswersDaoImpl {
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }
}

#[async_trait]
impl AnswersDao for AnswersDaoImpl {
    async fn create_answer(&self, answer: Answer) -> Result<AnswerDetail, DBError> {
        let uuid = parse_uuid(&answer.question_uuid)?;

        let record = sqlx::query!(
            "INSERT INTO answers (question_uuid, content) VALUES ($1, $2) RETURNING *",
            uuid,
            answer.content
        )
        .fetch_one(&self.db)
        .await
        .map_err(|error| match error {
            sqlx::Error::Database(e) if e.is_foreign_key_violation() => {
                DBError::InvalidUUID(answer.question_uuid)
            }
            other => DBError::Other(other),
        })?;

        Ok(AnswerDetail {
            answer_uuid: record.answer_uuid.to_string(),
            question_uuid: record.question_uuid.to_string(),
            content: record.content,
            created_at: record.created_at.to_string(),
        })
    }

    async fn delete_answer(&self, answer_uuid: String) -> Result<Option<String>, DBError> {
        let uuid = parse_uuid(&answer_uuid)?;
        let deleted = sqlx::query!(
            "DELETE FROM answers WHERE answer_uuid = $1 RETURNING question_uuid",
            uuid
        )
        .fetch_optional(&self.db)
        .await?;
        Ok(deleted.map(|record| record.question_uuid.to_string()))
    }

    async fn get_answers(&self, question_uuid: String) -> Result<Vec<AnswerDetail>, DBError> {
        let uuid = parse_uuid(&question_uuid)?;
        let records = sqlx::query!(
            "SELECT * FROM answers WHERE question_uuid = $1 ORDER BY created_at",
            uuid
        )
        .fetch_all(&self.db)
        .await?;

        Ok(records
            .into_iter()
            .map(|r| AnswerDetail {
                answer_uuid: r.answer_uuid.to_string(),
                question_uuid: r.question_uuid.to_string(),
                content: r.content,
                created_at: r.created_at.to_string(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::Question,
        persistence::questions_dao::{QuestionsDao, QuestionsDaoImpl},
    };

    const UNKNOWN_UUID: &str = "a22abcd2-22ab-2222-a22b-2abc2a2b22cc";

    async fn new_question(pool: &PgPool) -> String {
        QuestionsDaoImpl::new(pool.clone())
            .create_question(Question { title: "t".to_owned(), description: "d".to_owned() })
            .await
            .unwrap()
            .question_uuid
    }

    fn answer_to(question_uuid: &str) -> Answer {
        Answer { question_uuid: question_uuid.to_owned(), content: "content".to_owned() }
    }

    #[sqlx::test]
    async fn created_answer_should_be_listed_under_its_question(pool: PgPool) {
        let question = new_question(&pool).await;
        let other_question = new_question(&pool).await;
        let dao = AnswersDaoImpl::new(pool);

        let created = dao.create_answer(answer_to(&question)).await.unwrap();

        assert_eq!(dao.get_answers(question).await.unwrap(), vec![created]);
        assert!(dao.get_answers(other_question).await.unwrap().is_empty());
    }

    #[sqlx::test]
    async fn deleted_answer_should_be_gone(pool: PgPool) {
        let question = new_question(&pool).await;
        let dao = AnswersDaoImpl::new(pool);
        let created = dao.create_answer(answer_to(&question)).await.unwrap();

        let owner = dao.delete_answer(created.answer_uuid.clone()).await.unwrap();
        assert_eq!(owner, Some(question.clone()));
        assert_eq!(dao.delete_answer(created.answer_uuid).await.unwrap(), None);

        assert!(dao.get_answers(question).await.unwrap().is_empty());
    }

    #[sqlx::test]
    async fn bad_ids_should_be_reported(pool: PgPool) {
        let dao = AnswersDaoImpl::new(pool);
        let bad = "malformed";

        for result in [
            dao.create_answer(answer_to(bad)).await.map(|_| ()),
            dao.create_answer(answer_to(UNKNOWN_UUID)).await.map(|_| ()),
            dao.delete_answer(bad.to_owned()).await.map(|_| ()),
            dao.get_answers(bad.to_owned()).await.map(|_| ()),
        ] {
            assert!(matches!(result, Err(DBError::InvalidUUID(_))), "{result:?}");
        }
    }

    #[sqlx::test]
    async fn database_failure_should_be_reported(pool: PgPool) {
        let dao = AnswersDaoImpl::new(pool.clone());
        pool.close().await;
        let result = dao.create_answer(answer_to(UNKNOWN_UUID)).await;
        assert!(matches!(result, Err(DBError::Other(_))));
    }
}
