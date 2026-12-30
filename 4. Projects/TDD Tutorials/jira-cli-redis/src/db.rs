use std::fs;

use anyhow::{anyhow, Result};

use crate::cache::{CachedDatabase, RedisCache};
use crate::models::{DBState, Epic, Status, Story};

pub struct JiraDatabase {
    pub database: Box<dyn Database>,
}

impl JiraDatabase {
    pub fn new(file_path: String) -> Self {
        Self { database: Box::new(JSONFileDatabase { file_path }) }
    }

    /// Falls back to the plain file when Redis can't be reached.
    pub fn with_cache(file_path: String, redis_url: &str) -> Self {
        match RedisCache::connect(redis_url) {
            Ok(cache) => {
                let file = JSONFileDatabase { file_path };
                Self { database: Box::new(CachedDatabase::new(file, cache)) }
            }
            Err(_) => Self::new(file_path),
        }
    }

    pub fn read_db(&self) -> Result<DBState> {
        self.database.read_db()
    }

    pub fn create_epic(&self, epic: Epic) -> Result<u32> {
        let mut state = self.database.read_db()?;

        let new_id = state.last_item_id + 1;
        state.last_item_id = new_id;
        state.epics.insert(new_id, epic);

        self.database.write_db(&state)?;
        Ok(new_id)
    }

    pub fn create_story(&self, story: Story, epic_id: u32) -> Result<u32> {
        let mut state = self.database.read_db()?;

        let new_id = state.last_item_id + 1;
        state.last_item_id = new_id;
        state.stories.insert(new_id, story);
        state
            .epics
            .get_mut(&epic_id)
            .ok_or_else(|| anyhow!("could not find epic in database!"))?
            .stories
            .push(new_id);

        self.database.write_db(&state)?;
        Ok(new_id)
    }

    pub fn delete_epic(&self, epic_id: u32) -> Result<()> {
        let mut state = self.database.read_db()?;

        let epic = state
            .epics
            .remove(&epic_id)
            .ok_or_else(|| anyhow!("could not find epic in database!"))?;
        for story_id in &epic.stories {
            state.stories.remove(story_id);
        }

        self.database.write_db(&state)
    }

    pub fn delete_story(&self, epic_id: u32, story_id: u32) -> Result<()> {
        let mut state = self.database.read_db()?;

        let epic = state
            .epics
            .get_mut(&epic_id)
            .ok_or_else(|| anyhow!("could not find epic in database!"))?;
        let index = epic
            .stories
            .iter()
            .position(|id| *id == story_id)
            .ok_or_else(|| anyhow!("story id not found in epic stories vector"))?;
        epic.stories.remove(index);
        state.stories.remove(&story_id);

        self.database.write_db(&state)
    }

    pub fn update_epic_status(&self, epic_id: u32, status: Status) -> Result<()> {
        let mut state = self.database.read_db()?;

        state
            .epics
            .get_mut(&epic_id)
            .ok_or_else(|| anyhow!("could not find epic in database!"))?
            .status = status;

        self.database.write_db(&state)
    }

    pub fn update_story_status(&self, story_id: u32, status: Status) -> Result<()> {
        let mut state = self.database.read_db()?;

        state
            .stories
            .get_mut(&story_id)
            .ok_or_else(|| anyhow!("could not find story in database!"))?
            .status = status;

        self.database.write_db(&state)
    }
}

pub trait Database {
    fn read_db(&self) -> Result<DBState>;
    fn write_db(&self, db_state: &DBState) -> Result<()>;
}

#[cfg(test)]
pub mod test_utils {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    pub struct MockDB {
        state: RefCell<DBState>,
    }

    impl MockDB {
        pub fn new() -> Self {
            Self {
                state: RefCell::new(DBState {
                    last_item_id: 0,
                    epics: HashMap::new(),
                    stories: HashMap::new(),
                }),
            }
        }
    }

    impl Database for MockDB {
        fn read_db(&self) -> Result<DBState> {
            Ok(self.state.borrow().clone())
        }

        fn write_db(&self, db_state: &DBState) -> Result<()> {
            *self.state.borrow_mut() = db_state.clone();
            Ok(())
        }
    }

    pub fn mock_jira() -> JiraDatabase {
        JiraDatabase { database: Box::new(MockDB::new()) }
    }

    pub fn epic() -> Epic {
        Epic::new("epic".to_owned(), "about the epic".to_owned())
    }

    pub fn story() -> Story {
        Story::new("story".to_owned(), "about the story".to_owned())
    }
}

struct JSONFileDatabase {
    pub file_path: String,
}

impl Database for JSONFileDatabase {
    fn read_db(&self) -> Result<DBState> {
        let content = fs::read_to_string(&self.file_path)?;
        Ok(serde_json::from_str(&content)?)
    }

    fn write_db(&self, db_state: &DBState) -> Result<()> {
        fs::write(&self.file_path, serde_json::to_vec(db_state)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod json_file {
        use super::*;
        use std::{collections::HashMap, io::Write};

        /// Returns the file too: the temporary file is deleted when it is dropped.
        fn db_with(contents: &str) -> (JSONFileDatabase, tempfile::NamedTempFile) {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            write!(file, "{contents}").unwrap();
            let file_path = file.path().to_str().unwrap().to_owned();
            (JSONFileDatabase { file_path }, file)
        }

        #[test]
        fn read_should_fail_with_invalid_path() {
            let db = JSONFileDatabase { file_path: "INVALID_PATH".to_owned() };
            assert!(db.read_db().is_err());
        }

        #[test]
        fn read_should_fail_with_invalid_json() {
            let (db, _file) = db_with(r#"{ "last_item_id": 0 epics: {} }"#);
            assert!(db.read_db().is_err());
        }

        #[test]
        fn write_then_read_should_return_the_same_state() {
            let (db, _file) = db_with("");
            let mut epic = Epic::new("epic".to_owned(), "".to_owned());
            epic.stories.push(2);
            let state = DBState {
                last_item_id: 2,
                epics: HashMap::from([(1, epic)]),
                stories: HashMap::from([(2, Story::new("story".to_owned(), "".to_owned()))]),
            };

            db.write_db(&state).unwrap();

            assert_eq!(db.read_db().unwrap(), state);
        }
    }

    use super::test_utils::*;

    #[test]
    fn create_epic_should_store_it_under_a_new_id() {
        let db = mock_jira();

        let id = db.create_epic(epic()).unwrap();

        let state = db.read_db().unwrap();
        assert_eq!(id, 1);
        assert_eq!(state.last_item_id, 1);
        assert_eq!(state.epics.get(&id), Some(&epic()));
    }

    #[test]
    fn create_story_should_fail_without_an_epic() {
        assert!(mock_jira().create_story(story(), 999).is_err());
    }

    #[test]
    fn create_story_should_link_it_to_the_epic() {
        let db = mock_jira();
        let epic_id = db.create_epic(epic()).unwrap();

        let id = db.create_story(story(), epic_id).unwrap();

        let state = db.read_db().unwrap();
        assert_eq!(id, 2);
        assert_eq!(state.last_item_id, 2);
        assert_eq!(state.epics[&epic_id].stories, vec![id]);
        assert_eq!(state.stories.get(&id), Some(&story()));
    }

    #[test]
    fn operations_should_fail_for_unknown_ids() {
        let db = mock_jira();
        let epic_id = db.create_epic(epic()).unwrap();
        let story_id = db.create_story(story(), epic_id).unwrap();

        assert!(db.delete_epic(999).is_err());
        assert!(db.delete_story(999, story_id).is_err());
        assert!(db.delete_story(epic_id, 999).is_err());
        assert!(db.update_epic_status(999, Status::Closed).is_err());
        assert!(db.update_story_status(999, Status::Closed).is_err());
    }

    #[test]
    fn delete_epic_should_delete_its_stories_too() {
        let db = mock_jira();
        let epic_id = db.create_epic(epic()).unwrap();
        db.create_story(story(), epic_id).unwrap();

        db.delete_epic(epic_id).unwrap();

        let state = db.read_db().unwrap();
        assert!(state.epics.is_empty());
        assert!(state.stories.is_empty());
        assert_eq!(state.last_item_id, 2, "ids are never reused");
    }

    #[test]
    fn delete_story_should_unlink_it_from_the_epic() {
        let db = mock_jira();
        let epic_id = db.create_epic(epic()).unwrap();
        let story_id = db.create_story(story(), epic_id).unwrap();

        db.delete_story(epic_id, story_id).unwrap();

        let state = db.read_db().unwrap();
        assert!(state.epics[&epic_id].stories.is_empty());
        assert!(state.stories.is_empty());
    }

    #[test]
    fn update_status_should_change_only_the_status() {
        let db = mock_jira();
        let epic_id = db.create_epic(epic()).unwrap();
        let story_id = db.create_story(story(), epic_id).unwrap();

        db.update_epic_status(epic_id, Status::Closed).unwrap();
        db.update_story_status(story_id, Status::Resolved).unwrap();

        let state = db.read_db().unwrap();
        assert_eq!(state.epics[&epic_id].status, Status::Closed);
        assert_eq!(state.epics[&epic_id].name, "epic");
        assert_eq!(state.stories[&story_id].status, Status::Resolved);
    }
}
