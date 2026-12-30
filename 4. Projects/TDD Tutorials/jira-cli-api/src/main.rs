use anyhow::Result;
use clap::Parser;
use my_jira::{
    api,
    cli::{self, Cli, Command, Printer},
    db::JiraDatabase,
    menu,
};

fn main() -> Result<()> {
    let cli = Cli::parse();
    let db = JiraDatabase::new(cli.file);
    // Removes colour codes when the output isn't a terminal.
    let mut printer = Printer { out: anstream::stdout().lock(), json: cli.json };

    match cli.command {
        None => {
            drop(printer);
            menu::run(db);
            Ok(())
        }
        Some(Command::Epic { command }) => cli::run_epic(command, &db, &mut printer),
        Some(Command::Story { command }) => cli::run_story(command, &db, &mut printer),
        Some(Command::Serve { addr }) => {
            drop(printer);
            tokio::runtime::Runtime::new()?.block_on(api::serve(db, addr))
        }
    }
}
