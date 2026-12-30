use clap::Args;
use serde::Deserialize;

use crate::{
    db::JiraDatabase,
    error::JiraError,
    models::{Epic, Priority, Status, Story},
    queries::WithId,
};

#[derive(Args, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct NewItem {
    pub name: String,
    #[arg(short, long, default_value = "")]
    #[serde(default)]
    pub description: String,
    #[arg(short, long, value_enum, default_value_t)]
    #[serde(default)]
    pub priority: Priority,
}

/// `None` means "leave it as it is".
#[derive(Args, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Changes {
    #[arg(short, long)]
    pub name: Option<String>,
    #[arg(short, long)]
    pub description: Option<String>,
    #[arg(short, long, value_enum)]
    pub status: Option<Status>,
    #[arg(short, long, value_enum)]
    pub priority: Option<Priority>,
}

fn valid_name(name: String) -> Result<String, JiraError> {
    match name.trim() {
        "" => Err(JiraError::Invalid("the name must not be empty")),
        name => Ok(name.to_owned()),
    }
}

impl Changes {
    fn apply(
        self,
        name: &mut String,
        description: &mut String,
        status: &mut Status,
        priority: &mut Priority,
    ) -> Result<(), JiraError> {
        let Self { name: None, description: None, status: None, priority: None } = self else {
            if let Some(new) = self.name {
                *name = valid_name(new)?;
            }
            *description = self.description.unwrap_or(std::mem::take(description));
            *status = self.status.unwrap_or(*status);
            *priority = self.priority.unwrap_or(*priority);
            return Ok(());
        };
        Err(JiraError::Invalid("nothing to change"))
    }
}

impl JiraDatabase {
    pub fn add_epic(&self, new: NewItem) -> Result<WithId<Epic>, JiraError> {
        let mut item = Epic::new(valid_name(new.name)?, new.description);
        item.priority = new.priority;
        let id = self.create_epic(item.clone())?;
        Ok(WithId { id, item })
    }

    pub fn add_story(&self, epic_id: u32, new: NewItem) -> Result<WithId<Story>, JiraError> {
        let mut item = Story::new(valid_name(new.name)?, new.description);
        item.priority = new.priority;
        let id = self.create_story(item.clone(), epic_id)?;
        Ok(WithId { id, item })
    }

    pub fn edit_epic(&self, id: u32, changes: Changes) -> Result<WithId<Epic>, JiraError> {
        self.update(|state| {
            let epic = state.epics.get_mut(&id).ok_or(JiraError::no_epic(id))?;
            let Epic { name, description, status, priority, .. } = epic;
            changes.apply(name, description, status, priority)?;
            Ok(WithId { id, item: epic.clone() })
        })
    }

    pub fn edit_story(&self, id: u32, changes: Changes) -> Result<WithId<Story>, JiraError> {
        self.update(|state| {
            let story = state.stories.get_mut(&id).ok_or(JiraError::no_story(id))?;
            let Story { name, description, status, priority } = story;
            changes.apply(name, description, status, priority)?;
            Ok(WithId { id, item: story.clone() })
        })
    }

    pub fn remove_story(&self, id: u32) -> Result<(), JiraError> {
        self.update(|state| {
            state.stories.remove(&id).ok_or(JiraError::no_story(id))?;
            for epic in state.epics.values_mut() {
                epic.stories.retain(|story_id| *story_id != id);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::*;

    fn new_item(name: &str) -> NewItem {
        NewItem { name: name.to_owned(), description: "why".to_owned(), priority: Priority::High }
    }

    #[test]
    fn adding_should_return_the_stored_item() {
        let db = mock_jira();

        let epic = db.add_epic(new_item("  Launch ")).unwrap();
        let story = db.add_story(epic.id, new_item("Poster")).unwrap();

        assert_eq!((epic.id, epic.item.name.as_str()), (1, "Launch"));
        assert_eq!(epic.item.priority, Priority::High);
        assert_eq!(db.story(2).unwrap(), story);
    }

    #[test]
    fn editing_should_change_only_what_was_given() {
        let db = mock_jira();
        db.add_epic(new_item("Launch")).unwrap();
        db.add_story(1, new_item("Poster")).unwrap();

        let done = Changes { status: Some(Status::Closed), ..Default::default() };
        let epic = db.edit_epic(1, done).unwrap();
        let renamed = Changes { name: Some("Banner".to_owned()), ..Default::default() };
        let story = db.edit_story(2, renamed).unwrap();

        assert_eq!((epic.item.status, epic.item.name.as_str()), (Status::Closed, "Launch"));
        assert_eq!((story.item.status, story.item.name.as_str()), (Status::Open, "Banner"));
        assert_eq!(db.epic(1).unwrap(), epic);
        assert_eq!(db.story(2).unwrap(), story);
    }

    #[test]
    fn blank_names_and_empty_edits_should_be_refused() {
        let db = mock_jira();
        db.add_epic(new_item("Launch")).unwrap();

        let blank = Changes { name: Some(" ".to_owned()), ..Default::default() };
        assert!(matches!(db.add_epic(new_item(" ")), Err(JiraError::Invalid(_))));
        assert!(matches!(db.edit_epic(1, blank), Err(JiraError::Invalid(_))));
        assert!(matches!(db.edit_epic(1, Changes::default()), Err(JiraError::Invalid(_))));
        assert_eq!(db.epic(1).unwrap().item.name, "Launch");
    }

    #[test]
    fn a_story_should_be_removable_by_its_id_alone() {
        let db = mock_jira();
        db.add_epic(new_item("Launch")).unwrap();
        db.add_story(1, new_item("Poster")).unwrap();

        db.remove_story(2).unwrap();

        assert!(db.story(2).is_err());
        assert!(db.epic(1).unwrap().item.stories.is_empty());
        assert!(matches!(db.remove_story(2), Err(JiraError::NotFound { kind: "story", id: 2 })));
    }
}
