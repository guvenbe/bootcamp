use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a client sends to create a question.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Question {
    pub title: String,
    pub description: String,
}

/// What the API returns: the same data plus what the database generated.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct QuestionDetail {
    pub question_uuid: String,
    pub title: String,
    pub description: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct QuestionId {
    pub question_uuid: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Answer {
    pub question_uuid: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct AnswerDetail {
    pub answer_uuid: String,
    pub question_uuid: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AnswerId {
    pub answer_uuid: String,
}

#[derive(Error, Debug)]
pub enum DBError {
    #[error("Invalid UUID provided: {0}")]
    InvalidUUID(String),
    #[error("Database error occurred")]
    Other(#[from] sqlx::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn question_should_be_read_from_json() {
        let question: Question =
            serde_json::from_value(json!({ "title": "T", "description": "D" })).unwrap();
        assert_eq!(question.title, "T");
        assert!(serde_json::from_value::<Question>(json!({ "title": "T" })).is_err());
    }

    #[test]
    fn answer_detail_should_be_written_as_json() {
        let detail = AnswerDetail {
            answer_uuid: "a".to_owned(),
            question_uuid: "q".to_owned(),
            content: "C".to_owned(),
            created_at: "now".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(detail).unwrap(),
            json!({ "answer_uuid": "a", "question_uuid": "q", "content": "C", "created_at": "now" })
        );
    }
}
