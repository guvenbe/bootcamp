use std::any::Any;
use std::rc::Rc;

use anyhow::{anyhow, Result};
use itertools::Itertools;

use crate::db::JiraDatabase;
use crate::models::Action;

mod page_helpers;
use page_helpers::*;

pub trait Page {
    fn draw_page(&self) -> Result<()>;
    fn handle_input(&self, input: &str) -> Result<Option<Action>>;
    fn as_any(&self) -> &dyn Any;
}

pub struct HomePage {
    pub db: Rc<JiraDatabase>,
}

impl Page for HomePage {
    fn draw_page(&self) -> Result<()> {
        println!("----------------------------- EPICS -----------------------------");
        println!("     id     |               name               |      status      ");

        let epics = self.db.read_db()?.epics;

        for id in epics.keys().sorted() {
            let epic = &epics[id];
            let id_col = get_column_string(&id.to_string(), 11);
            let name_col = get_column_string(&epic.name, 32);
            let status_col = get_column_string(&epic.status.to_string(), 17);
            println!("{id_col} | {name_col} | {status_col}");
        }

        println!("\n");
        println!("[q] quit | [c] create epic | [:id:] navigate to epic");
        Ok(())
    }

    fn handle_input(&self, input: &str) -> Result<Option<Action>> {
        let epics = self.db.read_db()?.epics;

        Ok(match input {
            "q" => Some(Action::Exit),
            "c" => Some(Action::CreateEpic),
            input => input
                .parse::<u32>()
                .ok()
                .filter(|id| epics.contains_key(id))
                .map(|epic_id| Action::NavigateToEpicDetail { epic_id }),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub struct EpicDetail {
    pub epic_id: u32,
    pub db: Rc<JiraDatabase>,
}

impl Page for EpicDetail {
    fn draw_page(&self) -> Result<()> {
        let state = self.db.read_db()?;
        let epic = state.epics.get(&self.epic_id).ok_or_else(|| anyhow!("could not find epic!"))?;

        println!("------------------------------ EPIC ------------------------------");
        println!("  id  |     name     |         description         |    status    ");
        let id_col = get_column_string(&self.epic_id.to_string(), 5);
        let name_col = get_column_string(&epic.name, 12);
        let desc_col = get_column_string(&epic.description, 27);
        let status_col = get_column_string(&epic.status.to_string(), 13);
        println!("{id_col} | {name_col} | {desc_col} | {status_col}\n");

        println!("---------------------------- STORIES ----------------------------");
        println!("     id     |               name               |      status      ");
        for id in epic.stories.iter().sorted() {
            let story = &state.stories[id];
            let id_col = get_column_string(&id.to_string(), 11);
            let name_col = get_column_string(&story.name, 32);
            let status_col = get_column_string(&story.status.to_string(), 17);
            println!("{id_col} | {name_col} | {status_col}");
        }

        println!("\n");
        println!("[p] previous | [u] update epic | [d] delete epic | [c] create story | [:id:] navigate to story");
        Ok(())
    }

    fn handle_input(&self, input: &str) -> Result<Option<Action>> {
        let state = self.db.read_db()?;
        let own_stories = state.epics.get(&self.epic_id).map(|epic| &epic.stories);
        let epic_id = self.epic_id;

        Ok(match input {
            "p" => Some(Action::NavigateToPreviousPage),
            "u" => Some(Action::UpdateEpicStatus { epic_id }),
            "d" => Some(Action::DeleteEpic { epic_id }),
            "c" => Some(Action::CreateStory { epic_id }),
            input => input
                .parse::<u32>()
                .ok()
                .filter(|id| own_stories.is_some_and(|stories| stories.contains(id)))
                .map(|story_id| Action::NavigateToStoryDetail { epic_id, story_id }),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub struct StoryDetail {
    pub epic_id: u32,
    pub story_id: u32,
    pub db: Rc<JiraDatabase>,
}

impl Page for StoryDetail {
    fn draw_page(&self) -> Result<()> {
        let state = self.db.read_db()?;
        let story = state.stories.get(&self.story_id).ok_or_else(|| anyhow!("could not find story!"))?;

        println!("------------------------------ STORY ------------------------------");
        println!("  id  |     name     |         description         |    status    ");
        let id_col = get_column_string(&self.story_id.to_string(), 5);
        let name_col = get_column_string(&story.name, 12);
        let desc_col = get_column_string(&story.description, 27);
        let status_col = get_column_string(&story.status.to_string(), 13);
        println!("{id_col} | {name_col} | {desc_col} | {status_col}");

        println!("\n");
        println!("[p] previous | [u] update story | [d] delete story");
        Ok(())
    }

    fn handle_input(&self, input: &str) -> Result<Option<Action>> {
        let Self { epic_id, story_id, .. } = *self;

        Ok(match input {
            "p" => Some(Action::NavigateToPreviousPage),
            "u" => Some(Action::UpdateStoryStatus { story_id }),
            "d" => Some(Action::DeleteStory { epic_id, story_id }),
            _ => None,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::*;

    #[test]
    fn home_page_should_draw_and_map_input_to_actions() {
        let db = Rc::new(mock_jira());
        let epic_id = db.create_epic(epic()).unwrap();
        let page = HomePage { db };

        assert!(page.draw_page().is_ok());
        assert_eq!(page.handle_input("q").unwrap(), Some(Action::Exit));
        assert_eq!(page.handle_input("c").unwrap(), Some(Action::CreateEpic));
        assert_eq!(page.handle_input("1").unwrap(), Some(Action::NavigateToEpicDetail { epic_id }));
        for junk in ["", "999", "j983f2j", "q983f2j", "q\n"] {
            assert_eq!(page.handle_input(junk).unwrap(), None, "input {junk:?}");
        }
    }

    #[test]
    fn epic_page_should_draw_and_map_input_to_actions() {
        let db = Rc::new(mock_jira());
        let epic_id = db.create_epic(epic()).unwrap();
        let story_id = db.create_story(story(), epic_id).unwrap();
        let page = EpicDetail { epic_id, db };

        assert!(page.draw_page().is_ok());
        assert_eq!(page.handle_input("p").unwrap(), Some(Action::NavigateToPreviousPage));
        assert_eq!(page.handle_input("u").unwrap(), Some(Action::UpdateEpicStatus { epic_id }));
        assert_eq!(page.handle_input("d").unwrap(), Some(Action::DeleteEpic { epic_id }));
        assert_eq!(page.handle_input("c").unwrap(), Some(Action::CreateStory { epic_id }));
        assert_eq!(
            page.handle_input("2").unwrap(),
            Some(Action::NavigateToStoryDetail { epic_id, story_id })
        );
        for junk in ["", "999", "p983f2j", "p\n"] {
            assert_eq!(page.handle_input(junk).unwrap(), None, "input {junk:?}");
        }
    }

    #[test]
    fn story_page_should_draw_and_map_input_to_actions() {
        let db = Rc::new(mock_jira());
        let epic_id = db.create_epic(epic()).unwrap();
        let story_id = db.create_story(story(), epic_id).unwrap();
        let page = StoryDetail { epic_id, story_id, db };

        assert!(page.draw_page().is_ok());
        assert_eq!(page.handle_input("p").unwrap(), Some(Action::NavigateToPreviousPage));
        assert_eq!(page.handle_input("u").unwrap(), Some(Action::UpdateStoryStatus { story_id }));
        assert_eq!(page.handle_input("d").unwrap(), Some(Action::DeleteStory { epic_id, story_id }));
        for junk in ["", "1", "p983f2j", "p\n"] {
            assert_eq!(page.handle_input(junk).unwrap(), None, "input {junk:?}");
        }
    }

    #[test]
    fn drawing_a_missing_item_should_fail() {
        let db = Rc::new(mock_jira());
        assert!(EpicDetail { epic_id: 999, db: Rc::clone(&db) }.draw_page().is_err());
        assert!(StoryDetail { epic_id: 1, story_id: 999, db }.draw_page().is_err());
    }

    #[test]
    fn epic_page_should_ignore_stories_of_other_epics() {
        let db = Rc::new(mock_jira());
        let epic_id = db.create_epic(epic()).unwrap();
        let other_epic_id = db.create_epic(epic()).unwrap();
        let other_story_id = db.create_story(story(), other_epic_id).unwrap();

        let page = EpicDetail { epic_id, db };

        assert_eq!(page.handle_input(&other_story_id.to_string()).unwrap(), None);
    }
}
