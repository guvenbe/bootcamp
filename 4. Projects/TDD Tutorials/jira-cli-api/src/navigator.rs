use std::rc::Rc;

use anyhow::{Context, Result};

use crate::{
    db::JiraDatabase,
    models::Action,
    ui::{EpicDetail, HomePage, Page, Prompts, StoryDetail},
};

pub struct Navigator {
    pages: Vec<Box<dyn Page>>,
    prompts: Prompts,
    db: Rc<JiraDatabase>,
}

impl Navigator {
    pub fn new(db: Rc<JiraDatabase>) -> Self {
        Self {
            pages: vec![Box::new(HomePage { db: Rc::clone(&db) })],
            prompts: Prompts::new(),
            db,
        }
    }

    pub fn get_current_page(&self) -> Option<&dyn Page> {
        self.pages.last().map(|page| page.as_ref())
    }

    pub fn handle_action(&mut self, action: Action) -> Result<()> {
        match action {
            Action::NavigateToEpicDetail { epic_id } => {
                self.pages.push(Box::new(EpicDetail { epic_id, db: Rc::clone(&self.db) }));
            }
            Action::NavigateToStoryDetail { epic_id, story_id } => {
                self.pages.push(Box::new(StoryDetail { epic_id, story_id, db: Rc::clone(&self.db) }));
            }
            Action::NavigateToPreviousPage => {
                self.pages.pop();
            }
            Action::CreateEpic => {
                let epic = (self.prompts.create_epic)();
                self.db.create_epic(epic).context("failed to create epic!")?;
            }
            Action::UpdateEpicStatus { epic_id } => {
                if let Some(status) = (self.prompts.update_status)() {
                    self.db.update_epic_status(epic_id, status).context("failed to update epic!")?;
                }
            }
            Action::DeleteEpic { epic_id } => {
                if (self.prompts.delete_epic)() {
                    self.db.delete_epic(epic_id).context("failed to delete epic!")?;
                    self.pages.pop();
                }
            }
            Action::CreateStory { epic_id } => {
                let story = (self.prompts.create_story)();
                self.db.create_story(story, epic_id).context("failed to create story!")?;
            }
            Action::UpdateStoryStatus { story_id } => {
                if let Some(status) = (self.prompts.update_status)() {
                    self.db.update_story_status(story_id, status).context("failed to update story!")?;
                }
            }
            Action::DeleteStory { epic_id, story_id } => {
                if (self.prompts.delete_story)() {
                    self.db.delete_story(epic_id, story_id).context("failed to delete story!")?;
                    self.pages.pop();
                }
            }
            Action::Exit => self.pages.clear(),
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::test_utils::*, models::Status};

    fn is_on<P: Page + 'static>(nav: &Navigator) -> bool {
        nav.get_current_page().unwrap().as_any().is::<P>()
    }

    #[test]
    fn should_start_on_the_home_page() {
        let nav = Navigator::new(Rc::new(mock_jira()));
        assert_eq!(nav.pages.len(), 1);
        assert!(is_on::<HomePage>(&nav));
    }

    #[test]
    fn should_push_and_pop_pages() {
        let mut nav = Navigator::new(Rc::new(mock_jira()));

        nav.handle_action(Action::NavigateToEpicDetail { epic_id: 1 }).unwrap();
        assert!(is_on::<EpicDetail>(&nav));
        nav.handle_action(Action::NavigateToStoryDetail { epic_id: 1, story_id: 2 }).unwrap();
        assert!(is_on::<StoryDetail>(&nav));

        nav.handle_action(Action::NavigateToPreviousPage).unwrap();
        assert!(is_on::<EpicDetail>(&nav));
        nav.handle_action(Action::NavigateToPreviousPage).unwrap();
        nav.handle_action(Action::NavigateToPreviousPage).unwrap();
        assert!(nav.get_current_page().is_none());
        nav.handle_action(Action::NavigateToPreviousPage).unwrap();
    }

    #[test]
    fn exit_should_clear_every_page() {
        let mut nav = Navigator::new(Rc::new(mock_jira()));
        nav.handle_action(Action::NavigateToEpicDetail { epic_id: 1 }).unwrap();
        nav.handle_action(Action::Exit).unwrap();
        assert!(nav.get_current_page().is_none());
    }

    #[test]
    fn should_create_and_update_items_from_prompts() {
        let db = Rc::new(mock_jira());
        let mut nav = Navigator::new(Rc::clone(&db));
        nav.prompts.create_epic = Box::new(epic);
        nav.prompts.create_story = Box::new(story);
        nav.prompts.update_status = Box::new(|| Some(Status::InProgress));

        nav.handle_action(Action::CreateEpic).unwrap();
        nav.handle_action(Action::CreateStory { epic_id: 1 }).unwrap();
        nav.handle_action(Action::UpdateEpicStatus { epic_id: 1 }).unwrap();
        nav.handle_action(Action::UpdateStoryStatus { story_id: 2 }).unwrap();

        let state = db.read_db().unwrap();
        assert_eq!(state.epics[&1].name, "epic");
        assert_eq!(state.epics[&1].status, Status::InProgress);
        assert_eq!(state.stories[&2].status, Status::InProgress);
    }

    #[test]
    fn delete_should_ask_first_and_then_leave_the_page() {
        let db = Rc::new(mock_jira());
        let epic_id = db.create_epic(epic()).unwrap();
        let mut nav = Navigator::new(Rc::clone(&db));
        nav.handle_action(Action::NavigateToEpicDetail { epic_id }).unwrap();

        nav.prompts.delete_epic = Box::new(|| false);
        nav.handle_action(Action::DeleteEpic { epic_id }).unwrap();
        assert_eq!(db.read_db().unwrap().epics.len(), 1);
        assert!(is_on::<EpicDetail>(&nav));

        nav.prompts.delete_epic = Box::new(|| true);
        nav.handle_action(Action::DeleteEpic { epic_id }).unwrap();
        assert!(db.read_db().unwrap().epics.is_empty());
        assert!(is_on::<HomePage>(&nav));
    }
}
