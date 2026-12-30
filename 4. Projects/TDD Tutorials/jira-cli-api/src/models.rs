/// What epics and stories have in common.
pub trait Item: Serialize {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn status(&self) -> Status;
    fn priority(&self) -> Priority;
}

macro_rules! impl_item {
    ($($type:ty),*) => {$(
        impl Item for $type {
            fn name(&self) -> &str { &self.name }
            fn description(&self) -> &str { &self.description }
            fn status(&self) -> Status { self.status }
            fn priority(&self) -> Priority { self.priority }
        }
    )*};
}
impl_item!(Epic, Story);

use clap::ValueEnum;

#[derive(
    Serialize, Deserialize, ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
}

impl Display for Priority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    NavigateToEpicDetail { epic_id: u32 },
    NavigateToStoryDetail { epic_id: u32, story_id: u32 },
    NavigateToPreviousPage,
    CreateEpic,
    UpdateEpicStatus { epic_id: u32 },
    DeleteEpic { epic_id: u32 },
    CreateStory { epic_id: u32 },
    UpdateStoryStatus { story_id: u32 },
    DeleteStory { epic_id: u32, story_id: u32 },
    Exit,
}

use std::fmt::Display;

impl Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // pad() respects width specifiers such as {:<10}; write!() would ignore them.
        f.pad(match self {
            Self::Open => "OPEN",
            Self::InProgress => "IN PROGRESS",
            Self::Resolved => "RESOLVED",
            Self::Closed => "CLOSED",
        })
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
#[derive(Copy, ValueEnum)]
pub enum Status {
    Open,
    InProgress,
    Resolved,
    Closed,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct Epic {
    pub name: String,
    pub description: String,
    pub status: Status,
    #[serde(default)]
    pub priority: Priority,
    pub stories: Vec<u32>,
}

impl Epic {
    pub fn new(name: String, description: String) -> Self {
        Self {
            name,
            description,
            status: Status::Open,
            priority: Priority::default(),
            stories: vec![],
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct Story {
    pub name: String,
    pub description: String,
    pub status: Status,
    #[serde(default)]
    pub priority: Priority,
}

impl Story {
    pub fn new(name: String, description: String) -> Self {
        Self { name, description, status: Status::Open, priority: Priority::default() }
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
#[derive(Default)]
pub struct DBState {
    pub last_item_id: u32,
    pub epics: HashMap<u32, Epic>,
    pub stories: HashMap<u32, Story>,
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_state_should_match_the_json_format() {
        let json = r#"{
            "last_item_id": 2,
            "epics": {
                "1": { "name": "E", "description": "epic", "status": "InProgress", "stories": [2] }
            },
            "stories": {
                "2": { "name": "S", "description": "story", "status": "Closed" }
            }
        }"#;

        let state: DBState = serde_json::from_str(json).unwrap();

        assert_eq!(state.last_item_id, 2);
        assert_eq!(state.epics[&1].status, Status::InProgress);
        assert_eq!(state.epics[&1].stories, vec![2]);
        assert_eq!(state.stories[&2].status, Status::Closed);
    }

    #[test]
    fn new_items_should_start_open() {
        let epic = Epic::new("E".to_owned(), "".to_owned());
        let story = Story::new("S".to_owned(), "".to_owned());

        assert_eq!(epic.status, Status::Open);
        assert!(epic.stories.is_empty());
        assert_eq!(story.status, Status::Open);
    }

    #[test]
    fn status_should_display_in_capitals() {
        assert_eq!(Status::Open.to_string(), "OPEN");
        assert_eq!(Status::InProgress.to_string(), "IN PROGRESS");
        assert_eq!(Status::Resolved.to_string(), "RESOLVED");
        assert_eq!(Status::Closed.to_string(), "CLOSED");
    }

    #[test]
    fn items_saved_before_priorities_existed_should_load_as_medium() {
        let json = r#"{ "name": "S", "description": "", "status": "Open" }"#;
        let story: Story = serde_json::from_str(json).unwrap();
        assert_eq!(story.priority, Priority::Medium);
    }

    #[test]
    fn priorities_should_have_an_order() {
        assert!(Priority::High > Priority::Medium);
        assert!(Priority::Medium > Priority::Low);
        assert_eq!(format!("{:<7}|", Priority::High), "HIGH   |");
    }
}
