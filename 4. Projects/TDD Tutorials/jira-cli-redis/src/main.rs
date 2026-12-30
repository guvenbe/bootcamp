use std::rc::Rc;

mod cache;
mod db;
mod io_utils;
mod models;
mod navigator;
mod ui;

use db::JiraDatabase;
use io_utils::{get_user_input, wait_for_key_press};
use navigator::Navigator;

fn main() {
    let file_path = "./data/db.json".to_owned();
    let db = Rc::new(match std::env::var("REDIS_URL") {
        Ok(url) => JiraDatabase::with_cache(file_path, &url),
        Err(_) => JiraDatabase::new(file_path),
    });
    let mut navigator = Navigator::new(db);

    while let Some(page) = navigator.get_current_page() {
        clearscreen::clear().unwrap();

        if let Err(error) = page.draw_page() {
            report("Error rendering page", error);
        }

        let input = get_user_input();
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
