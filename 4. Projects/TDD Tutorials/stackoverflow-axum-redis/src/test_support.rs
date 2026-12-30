use std::sync::Mutex;

use async_trait::async_trait;
use sqlx::types::Uuid;

use crate::{
    models::*,
    persistence::{answers_dao::AnswersDao, parse_uuid, questions_dao::QuestionsDao},
};

/// An in-memory stand-in for both DAOs.
#[derive(Default)]
pub struct FakeDao {
    questions: Mutex<Vec<QuestionDetail>>,
    answers: Mutex<Vec<AnswerDetail>>,
    is_broken: bool,
}

impl FakeDao {
    pub fn broken() -> Self {
        Self { is_broken: true, ..Default::default() }
    }

    fn check(&self) -> Result<(), DBError> {
        if self.is_broken { Err(DBError::Other(sqlx::Error::PoolClosed)) } else { Ok(()) }
    }
}

#[async_trait]
impl QuestionsDao for FakeDao {
    async fn create_question(&self, question: Question) -> Result<QuestionDetail, DBError> {
        self.check()?;
        let mut questions = self.questions.lock().unwrap();
        let detail = QuestionDetail {
            question_uuid: Uuid::from_u128(0xA000 + questions.len() as u128).to_string(),
            title: question.title,
            description: question.description,
            created_at: "now".to_owned(),
        };
        questions.push(detail.clone());
        Ok(detail)
    }

    async fn delete_question(&self, question_uuid: String) -> Result<(), DBError> {
        self.check()?;
        let id = parse_uuid(&question_uuid)?.to_string();
        self.questions.lock().unwrap().retain(|q| q.question_uuid != id);
        self.answers.lock().unwrap().retain(|a| a.question_uuid != id);
        Ok(())
    }

    async fn get_questions(&self) -> Result<Vec<QuestionDetail>, DBError> {
        self.check()?;
        Ok(self.questions.lock().unwrap().clone())
    }
}

#[async_trait]
impl AnswersDao for FakeDao {
    async fn create_answer(&self, answer: Answer) -> Result<AnswerDetail, DBError> {
        self.check()?;
        let mut answers = self.answers.lock().unwrap();
        let detail = AnswerDetail {
            answer_uuid: Uuid::from_u128(0xB000 + answers.len() as u128).to_string(),
            question_uuid: parse_uuid(&answer.question_uuid)?.to_string(),
            content: answer.content,
            created_at: "now".to_owned(),
        };
        answers.push(detail.clone());
        Ok(detail)
    }

    async fn delete_answer(&self, answer_uuid: String) -> Result<Option<String>, DBError> {
        self.check()?;
        let id = parse_uuid(&answer_uuid)?.to_string();
        let mut answers = self.answers.lock().unwrap();
        let position = answers.iter().position(|a| a.answer_uuid == id);
        Ok(position.map(|index| answers.remove(index).question_uuid))
    }

    async fn get_answers(&self, question_uuid: String) -> Result<Vec<AnswerDetail>, DBError> {
        self.check()?;
        let id = parse_uuid(&question_uuid)?.to_string();
        let answers = self.answers.lock().unwrap();
        Ok(answers.iter().filter(|a| a.question_uuid == id).cloned().collect())
    }
}
