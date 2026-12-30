use std::{io::Write, net::SocketAddr};

use anstyle::{AnsiColor, Style};
use anyhow::Result;
use clap::{Parser, Subcommand};
use serde::Serialize;

use crate::{
    changes::{Changes, NewItem},
    db::JiraDatabase,
    models::{Item, Status},
    queries::{Filter, WithId},
};

/// Track epics and stories. Without a command, opens the interactive menu.
#[derive(Parser, Debug)]
#[command(name = "jira", version)]
pub struct Cli {
    /// Where the data is stored
    #[arg(long, global = true, default_value = "./data/db.json")]
    pub file: String,
    /// Print JSON instead of a table
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Work with epics
    Epic {
        #[command(subcommand)]
        command: EpicCommand,
    },
    /// Work with stories
    Story {
        #[command(subcommand)]
        command: StoryCommand,
    },
    /// Start the HTTP API
    Serve {
        #[arg(long, default_value = "127.0.0.1:3000")]
        addr: SocketAddr,
    },
}

#[derive(Subcommand, Debug)]
pub enum EpicCommand {
    /// Create an epic
    Add(NewItem),
    /// List epics, most urgent first
    List(Filter),
    /// Show an epic and its stories
    Show { id: u32 },
    /// Change an epic
    Edit {
        id: u32,
        #[command(flatten)]
        changes: Changes,
    },
    /// Delete an epic and all of its stories
    Rm { id: u32 },
}

#[derive(Subcommand, Debug)]
pub enum StoryCommand {
    /// Create a story in an epic
    Add {
        epic_id: u32,
        #[command(flatten)]
        new: NewItem,
    },
    /// List the stories of an epic, most urgent first
    List {
        epic_id: u32,
        #[command(flatten)]
        filter: Filter,
    },
    /// Show a story
    Show { id: u32 },
    /// Change a story
    Edit {
        id: u32,
        #[command(flatten)]
        changes: Changes,
    },
    /// Delete a story
    Rm { id: u32 },
}

pub fn run_epic(
    command: EpicCommand,
    db: &JiraDatabase,
    printer: &mut Printer<impl Write>,
) -> Result<()> {
    match command {
        EpicCommand::Add(new) => printer.item(&db.add_epic(new)?),
        EpicCommand::List(filter) => printer.list(&db.epics(&filter)?),
        EpicCommand::Show { id } => {
            printer.item(&db.epic(id)?)?;
            if !printer.json {
                writeln!(printer.out, "\nStories")?;
                printer.list(&db.stories(id, &Filter::default())?)?;
            }
            Ok(())
        }
        EpicCommand::Edit { id, changes } => printer.item(&db.edit_epic(id, changes)?),
        EpicCommand::Rm { id } => {
            db.delete_epic(id)?;
            printer.removed("epic", id)
        }
    }
}

pub fn run_story(
    command: StoryCommand,
    db: &JiraDatabase,
    printer: &mut Printer<impl Write>,
) -> Result<()> {
    match command {
        StoryCommand::Add { epic_id, new } => printer.item(&db.add_story(epic_id, new)?),
        StoryCommand::List { epic_id, filter } => printer.list(&db.stories(epic_id, &filter)?),
        StoryCommand::Show { id } => printer.item(&db.story(id)?),
        StoryCommand::Edit { id, changes } => printer.item(&db.edit_story(id, changes)?),
        StoryCommand::Rm { id } => {
            db.remove_story(id)?;
            printer.removed("story", id)
        }
    }
}

pub struct Printer<W: Write> {
    pub out: W,
    pub json: bool,
}

impl<W: Write> Printer<W> {
    fn list<T: Item>(&mut self, items: &[WithId<T>]) -> Result<()> {
        if self.json {
            return self.write_json(items);
        }
        if items.is_empty() {
            writeln!(self.out, "Nothing found.")?;
            return Ok(());
        }
        writeln!(self.out, "  ID  PRIO    STATUS       NAME")?;
        for WithId { id, item } in items {
            let (status, style) = (item.status(), status_style(item.status()));
            writeln!(
                self.out,
                "{id:>4}  {:<6}  {style}{status:<11}{style:#}  {}",
                item.priority(),
                item.name()
            )?;
        }
        Ok(())
    }

    fn item<T: Item>(&mut self, found: &WithId<T>) -> Result<()> {
        if self.json {
            return self.write_json(found);
        }
        self.list(std::slice::from_ref(found))?;
        if !found.item.description().is_empty() {
            writeln!(self.out, "\n{}", found.item.description())?;
        }
        Ok(())
    }

    fn removed(&mut self, kind: &str, id: u32) -> Result<()> {
        if !self.json {
            writeln!(self.out, "Removed {kind} {id}.")?;
        }
        Ok(())
    }

    fn write_json(&mut self, value: &(impl Serialize + ?Sized)) -> Result<()> {
        writeln!(self.out, "{}", serde_json::to_string_pretty(value)?)?;
        Ok(())
    }
}

fn status_style(status: Status) -> Style {
    match status {
        Status::Open => AnsiColor::Cyan,
        Status::InProgress => AnsiColor::Yellow,
        Status::Resolved => AnsiColor::Green,
        Status::Closed => AnsiColor::BrightBlack,
    }
    .on_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::*;

    /// Runs a command line and returns what it printed, without colours.
    fn jira(db: &JiraDatabase, line: &str) -> Result<String> {
        let cli = Cli::try_parse_from(line.split(' '))?;
        let mut printer = Printer { out: Vec::new(), json: cli.json };
        match cli.command {
            Some(Command::Epic { command }) => run_epic(command, db, &mut printer)?,
            Some(Command::Story { command }) => run_story(command, db, &mut printer)?,
            other => panic!("not a data command: {other:?}"),
        }
        let text = String::from_utf8(printer.out)?;
        Ok(anstream::adapter::strip_str(&text).to_string())
    }

    #[test]
    fn epics_should_be_added_listed_edited_and_removed() {
        let db = mock_jira();

        let added = jira(&db, "jira epic add Launch --priority high").unwrap();
        assert!(added.contains("   1  HIGH    OPEN         Launch"), "{added}");

        jira(&db, "jira epic edit 1 --status in-progress").unwrap();
        let list = jira(&db, "jira epic list --status in-progress").unwrap();
        assert!(list.contains("   1  HIGH    IN PROGRESS  Launch"), "{list}");
        assert_eq!(jira(&db, "jira epic list --status closed").unwrap(), "Nothing found.\n");

        assert_eq!(jira(&db, "jira epic rm 1").unwrap(), "Removed epic 1.\n");
        assert!(jira(&db, "jira epic show 1").is_err());
    }

    #[test]
    fn showing_an_epic_should_include_its_stories() {
        let db = mock_jira();
        jira(&db, "jira epic add Launch -d Soon").unwrap();
        jira(&db, "jira story add 1 Poster").unwrap();

        let shown = jira(&db, "jira epic show 1").unwrap();

        assert!(shown.contains("Soon"), "{shown}");
        assert!(shown.contains("   2  MEDIUM  OPEN         Poster"), "{shown}");
    }

    #[test]
    fn json_output_should_be_valid_json() {
        let db = mock_jira();
        jira(&db, "jira epic add Launch").unwrap();
        jira(&db, "jira story add 1 Poster").unwrap();

        let list = jira(&db, "jira --json epic list").unwrap();
        let story = jira(&db, "jira story show 2 --json").unwrap();

        let list: serde_json::Value = serde_json::from_str(&list).unwrap();
        let story: serde_json::Value = serde_json::from_str(&story).unwrap();
        assert_eq!(list[0]["id"], 1);
        assert_eq!(story["name"], "Poster");
    }

    #[test]
    fn no_command_should_mean_the_menu() {
        let cli = Cli::try_parse_from(["jira"]).unwrap();
        assert!(cli.command.is_none());
        assert_eq!(cli.file, "./data/db.json");
    }

    #[test]
    fn bad_values_should_be_refused_while_parsing() {
        assert!(Cli::try_parse_from(["jira", "epic", "list", "--status", "lost"]).is_err());
        assert!(Cli::try_parse_from(["jira", "epic", "show", "one"]).is_err());
    }
}
