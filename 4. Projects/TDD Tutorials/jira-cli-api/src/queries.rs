use std::cmp::Reverse;

use clap::Args;
use serde::{Deserialize, Serialize};

use crate::{
    db::JiraDatabase,
    error::JiraError,
    models::{Epic, Item, Priority, Status, Story},
};

/// Used by the command line (`--status open`) and the API (`?status=Open`).
#[derive(Args, Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    /// Only items with this status
    #[arg(long, value_enum)]
    pub status: Option<Status>,
    /// Only items with this priority
    #[arg(long, value_enum)]
    pub priority: Option<Priority>,
    /// Only items whose name or description contains this text
    #[arg(long)]
    pub search: Option<String>,
}

impl Filter {
    fn accepts(&self, item: &impl Item) -> bool {
        self.status.is_none_or(|status| status == item.status())
            && self.priority.is_none_or(|priority| priority == item.priority())
            && self.search.as_ref().is_none_or(|text| {
                let text = text.to_lowercase();
                item.name().to_lowercase().contains(&text)
                    || item.description().to_lowercase().contains(&text)
            })
    }
}

/// The database keeps ids as map keys. Answers carry the id along with the item.
#[derive(Serialize, Debug, PartialEq)]
pub struct WithId<T> {
    pub id: u32,
    #[serde(flatten)]
    pub item: T,
}

fn select<T: Item>(items: impl Iterator<Item = (u32, T)>, filter: &Filter) -> Vec<WithId<T>> {
    let mut found: Vec<_> = items
        .filter(|(_, item)| filter.accepts(item))
        .map(|(id, item)| WithId { id, item })
        .collect();
    found.sort_by_key(|found| (Reverse(found.item.priority()), found.id));
    found
}

impl JiraDatabase {
    pub fn epics(&self, filter: &Filter) -> Result<Vec<WithId<Epic>>, JiraError> {
        Ok(select(self.read_db()?.epics.into_iter(), filter))
    }

    pub fn epic(&self, id: u32) -> Result<WithId<Epic>, JiraError> {
        let item = self.read_db()?.epics.remove(&id).ok_or(JiraError::no_epic(id))?;
        Ok(WithId { id, item })
    }

    pub fn stories(&self, epic_id: u32, filter: &Filter) -> Result<Vec<WithId<Story>>, JiraError> {
        let mut state = self.read_db()?;
        let epic = state.epics.remove(&epic_id).ok_or(JiraError::no_epic(epic_id))?;
        let stories =
            epic.stories.into_iter().filter_map(|id| Some((id, state.stories.remove(&id)?)));
        Ok(select(stories, filter))
    }

    pub fn story(&self, id: u32) -> Result<WithId<Story>, JiraError> {
        let item = self.read_db()?.stories.remove(&id).ok_or(JiraError::no_story(id))?;
        Ok(WithId { id, item })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::*;

    /// 1: Login page (Low, Open)   2: Billing (High, Closed)   3: Log export (High, Open)
    fn sample() -> JiraDatabase {
        let db = mock_jira();
        for (name, priority, status) in [
            ("Login page", Priority::Low, Status::Open),
            ("Billing", Priority::High, Status::Closed),
            ("Log export", Priority::High, Status::Open),
        ] {
            let mut epic = Epic::new(name.to_owned(), "".to_owned());
            epic.priority = priority;
            epic.status = status;
            db.create_epic(epic).unwrap();
        }
        db
    }

    fn ids(filter: Filter) -> Vec<u32> {
        sample().epics(&filter).unwrap().iter().map(|epic| epic.id).collect()
    }

    #[test]
    fn epics_should_be_listed_by_priority_and_then_id() {
        assert_eq!(ids(Filter::default()), vec![2, 3, 1]);
    }

    #[test]
    fn every_given_filter_should_apply() {
        let open = Some(Status::Open);
        let high = Some(Priority::High);
        let log = Some("LOG".to_owned());

        assert_eq!(ids(Filter { status: open, ..Default::default() }), vec![3, 1]);
        assert_eq!(ids(Filter { priority: high, ..Default::default() }), vec![2, 3]);
        assert_eq!(ids(Filter { search: log.clone(), ..Default::default() }), vec![3, 1]);
        assert_eq!(ids(Filter { status: open, priority: high, search: log }), vec![3]);
    }

    #[test]
    fn stories_should_belong_to_the_epic() {
        let db = sample();
        let story_id = db.create_story(story(), 1).unwrap();
        db.create_story(story(), 2).unwrap();

        let stories = db.stories(1, &Filter::default()).unwrap();

        assert_eq!(stories.len(), 1);
        assert_eq!(stories[0].id, story_id);
        assert_eq!(db.story(story_id).unwrap(), stories[0]);
        assert_eq!(db.epic(1).unwrap().item.stories, vec![story_id]);
    }

    #[test]
    fn unknown_ids_should_not_be_found() {
        let db = sample();
        assert!(matches!(db.epic(9), Err(JiraError::NotFound { kind: "epic", id: 9 })));
        assert!(matches!(db.story(9), Err(JiraError::NotFound { kind: "story", id: 9 })));
        assert!(db.stories(9, &Filter::default()).is_err());
    }

    #[test]
    fn the_id_should_sit_next_to_the_other_fields_in_json() {
        let json = serde_json::to_value(sample().epic(2).unwrap()).unwrap();
        assert_eq!(json["id"], 2);
        assert_eq!(json["name"], "Billing");
    }
}
