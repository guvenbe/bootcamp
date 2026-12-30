use sqlx::types::Uuid;

use crate::models::DBError;

pub mod answers_dao;
pub mod questions_dao;

/// Clients send ids as text. Reject bad ones before they reach the database.
pub fn parse_uuid(text: &str) -> Result<Uuid, DBError> {
    Uuid::parse_str(text).map_err(|_| DBError::InvalidUUID(text.to_owned()))
}
