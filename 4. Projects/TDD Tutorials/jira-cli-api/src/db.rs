use std::fs;

use anyhow::Result;

use crate::error::JiraError;

use crate::models::{DBState, Epic, Status, Story};

pub struct JiraDatabase {
    pub database: Box<dyn Database>,
}

impl JiraDatabase {
    pub fn new(file_path: String) -> Self {
        Self { database: Box::new(JSONFileDatabase { file_path }) }
    }

    pub fn read_db(&self) -> Result<DBState> {
        self.database.read_db()
    }

    /// Every change goes through here: lock, read, change, write.
    pub(crate) fn update<T>(
        &self,
        change: impl FnOnce(&mut DBState) -> Result<T, JiraError>,
    ) -> Result<T, JiraError> {
        let _lock = self.database.lock()?;
        let mut state = self.database.read_db()?;
        let value = change(&mut state)?;
        self.database.write_db(&state)?;
        Ok(value)
    }

    pub fn create_epic(&self, epic: Epic) -> Result<u32, JiraError> {
        self.update(|state| {
            state.last_item_id += 1;
            state.epics.insert(state.last_item_id, epic);
            Ok(state.last_item_id)
        })
    }

    pub fn create_story(&self, story: Story, epic_id: u32) -> Result<u32, JiraError> {
        self.update(|state| {
            let epic = state.epics.get_mut(&epic_id).ok_or(JiraError::no_epic(epic_id))?;
            state.last_item_id += 1;
            epic.stories.push(state.last_item_id);
            state.stories.insert(state.last_item_id, story);
            Ok(state.last_item_id)
        })
    }

    pub fn delete_epic(&self, epic_id: u32) -> Result<(), JiraError> {
        self.update(|state| {
            let epic = state.epics.remove(&epic_id).ok_or(JiraError::no_epic(epic_id))?;
            for story_id in &epic.stories {
                state.stories.remove(story_id);
            }
            Ok(())
        })
    }

    pub fn delete_story(&self, epic_id: u32, story_id: u32) -> Result<(), JiraError> {
        self.update(|state| {
            let epic = state.epics.get_mut(&epic_id).ok_or(JiraError::no_epic(epic_id))?;
            let index = epic
                .stories
                .iter()
                .position(|id| *id == story_id)
                .ok_or(JiraError::no_story(story_id))?;
            epic.stories.remove(index);
            state.stories.remove(&story_id);
            Ok(())
        })
    }

    pub fn update_epic_status(&self, epic_id: u32, status: Status) -> Result<(), JiraError> {
        self.update(|state| {
            let epic = state.epics.get_mut(&epic_id).ok_or(JiraError::no_epic(epic_id))?;
            epic.status = status;
            Ok(())
        })
    }

    pub fn update_story_status(&self, story_id: u32, status: Status) -> Result<(), JiraError> {
        self.update(|state| {
            let story = state.stories.get_mut(&story_id).ok_or(JiraError::no_story(story_id))?;
            story.status = status;
            Ok(())
        })
    }
}

pub trait Database: Send + Sync {
    fn read_db(&self) -> Result<DBState>;
    fn write_db(&self, db_state: &DBState) -> Result<()>;

    /// Waits for other writers. The lock is released when the returned file is dropped.
    fn lock(&self) -> Result<Option<fs::File>> {
        Ok(None)
    }
}

#[cfg(test)]
pub mod test_utils {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct MockDB {
        state: Mutex<DBState>,
    }

    impl Database for MockDB {
        fn read_db(&self) -> Result<DBState> {
            Ok(self.state.lock().unwrap().clone())
        }

        fn write_db(&self, db_state: &DBState) -> Result<()> {
            *self.state.lock().unwrap() = db_state.clone();
            Ok(())
        }
    }

    pub fn mock_jira() -> JiraDatabase {
        JiraDatabase { database: Box::new(MockDB::default()) }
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
        let temporary = format!("{}.tmp", self.file_path);
        fs::write(&temporary, serde_json::to_vec(db_state)?)?;
        fs::rename(&temporary, &self.file_path)?;
        Ok(())
    }

    fn lock(&self) -> Result<Option<fs::File>> {
        let file = fs::File::create(format!("{}.lock", self.file_path))?;
        file.lock()?;
        Ok(Some(file))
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

        #[test]
        fn simultaneous_writers_should_not_lose_updates() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("db.json").to_str().unwrap().to_owned();
            fs::write(&path, r#"{ "last_item_id": 0, "epics": {}, "stories": {} }"#).unwrap();

            std::thread::scope(|scope| {
                for _ in 0..8 {
                    // Each thread opens the file itself, like a separate program would.
                    let db = JiraDatabase::new(path.clone());
                    scope.spawn(move || {
                        for _ in 0..5 {
                            db.create_epic(epic()).unwrap();
                        }
                    });
                }
            });

            assert_eq!(JiraDatabase::new(path).read_db().unwrap().epics.len(), 40);
        }

        #[test]
        fn readers_should_never_see_half_a_file() {
            let (db, _file) = db_with("");
            let state = DBState::default();
            db.write_db(&state).unwrap();

            std::thread::scope(|scope| {
                let writer = scope.spawn(|| (0..2000).for_each(|_| db.write_db(&state).unwrap()));
                while !writer.is_finished() {
                    db.read_db().expect("read a half-written file");
                }
            });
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

    #[test]
    fn the_database_should_be_shareable_between_threads() {
        fn check<T: Send + Sync>() {}
        check::<JiraDatabase>();
    }

    #[test]
    fn a_missing_item_should_be_told_apart_from_a_broken_file() {
        let missing = mock_jira().delete_epic(999).unwrap_err();
        assert!(matches!(missing, JiraError::NotFound { kind: "epic", id: 999 }));
        assert_eq!(missing.to_string(), "epic 999 does not exist");

        let broken = JiraDatabase::new("no/such/file".to_owned()).delete_epic(1).unwrap_err();
        assert!(matches!(broken, JiraError::Storage(_)));
    }
}
