use crate::{
    io_utils::get_user_input,
    models::{Epic, Status, Story},
};

pub struct Prompts {
    pub create_epic: Box<dyn Fn() -> Epic>,
    pub create_story: Box<dyn Fn() -> Story>,
    pub delete_epic: Box<dyn Fn() -> bool>,
    pub delete_story: Box<dyn Fn() -> bool>,
    pub update_status: Box<dyn Fn() -> Option<Status>>,
}

impl Prompts {
    pub fn new() -> Self {
        Self {
            create_epic: Box::new(|| {
                let (name, description) = ask_name_and_description("Epic");
                Epic::new(name, description)
            }),
            create_story: Box::new(|| {
                let (name, description) = ask_name_and_description("Story");
                Story::new(name, description)
            }),
            delete_epic: Box::new(|| {
                is_yes(&ask("Are you sure you want to delete this epic? All stories in this epic will also be deleted [Y/n]: "))
            }),
            delete_story: Box::new(|| {
                is_yes(&ask("Are you sure you want to delete this story? [Y/n]: "))
            }),
            update_status: Box::new(|| {
                parse_status(&ask("New Status (1 - OPEN, 2 - IN-PROGRESS, 3 - RESOLVED, 4 - CLOSED): "))
            }),
        }
    }
}

fn ask(question: &str) -> String {
    println!("----------------------------");
    println!("{question}");
    get_user_input()
}

fn ask_name_and_description(kind: &str) -> (String, String) {
    let name = ask(&format!("{kind} Name: "));
    println!("{kind} Description: ");
    let description = get_user_input();
    (name.trim().to_owned(), description.trim().to_owned())
}

fn parse_status(input: &str) -> Option<Status> {
    match input.trim() {
        "1" => Some(Status::Open),
        "2" => Some(Status::InProgress),
        "3" => Some(Status::Resolved),
        "4" => Some(Status::Closed),
        _ => None,
    }
}

fn is_yes(input: &str) -> bool {
    input.trim() == "Y"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_should_be_chosen_by_number() {
        assert_eq!(parse_status("1\n"), Some(Status::Open));
        assert_eq!(parse_status("2"), Some(Status::InProgress));
        assert_eq!(parse_status("3"), Some(Status::Resolved));
        assert_eq!(parse_status("4"), Some(Status::Closed));
        assert_eq!(parse_status("5"), None);
        assert_eq!(parse_status("open"), None);
    }

    #[test]
    fn only_a_capital_y_should_confirm_a_delete() {
        assert!(is_yes("Y\n"));
        assert!(!is_yes("y"));
        assert!(!is_yes(""));
        assert!(!is_yes("Yes"));
    }
}
