use std::rc::Rc;

use crate::{
    db::JiraDatabase,
    io_utils::{next_command, wait_for_key_press},
    navigator::Navigator,
};

pub fn run(db: JiraDatabase) {
    let mut navigator = Navigator::new(Rc::new(db));

    while let Some(page) = navigator.get_current_page() {
        clearscreen::clear().unwrap();

        if let Err(error) = page.draw_page() {
            report("Error rendering page", error);
        }

        let Some(input) = next_command() else { return };
        match page.handle_input(input.trim()) {
            Ok(Some(action)) => {
                if let Err(error) = navigator.handle_action(action) {
                    report("Error handling user input", error);
                }
            }
            Ok(None) => {}
            Err(error) => report("Error getting user input", error),
        }
    }
}

fn report(what: &str, error: anyhow::Error) {
    println!("{what}: {error:#}\nPress Enter to continue...");
    wait_for_key_press();
}
