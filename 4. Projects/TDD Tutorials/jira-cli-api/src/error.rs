use thiserror::Error;

#[derive(Debug, Error)]
pub enum JiraError {
    #[error("{kind} {id} does not exist")]
    NotFound { kind: &'static str, id: u32 },
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Storage(#[from] anyhow::Error),
}

impl JiraError {
    pub fn no_epic(id: u32) -> Self {
        Self::NotFound { kind: "epic", id }
    }

    pub fn no_story(id: u32) -> Self {
        Self::NotFound { kind: "story", id }
    }
}
