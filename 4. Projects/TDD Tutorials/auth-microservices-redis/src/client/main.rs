use authentication::{auth_client::AuthClient, SignInRequest, SignOutRequest, SignUpRequest};
use clap::{Parser, Subcommand};

pub mod authentication {
    tonic::include_proto!("authentication");
}

#[derive(Parser)]
#[command(version, about = "Talk to the auth service")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug, PartialEq)]
enum Command {
    /// Create an account
    SignUp {
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// Open a session and print its token
    SignIn {
        #[arg(short, long)]
        username: String,
        #[arg(short, long)]
        password: String,
    },
    /// End a session
    SignOut {
        #[arg(short, long)]
        session_token: String,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse(); // before connecting, so --help works without a server

    let ip = std::env::var("AUTH_SERVICE_IP").unwrap_or("[::1]".to_owned());
    let mut client = AuthClient::connect(format!("http://{ip}:50051")).await?;

    match cli.command {
        Command::SignUp { username, password } => {
            let reply = client.sign_up(SignUpRequest { username, password }).await?;
            println!("{:?}", reply.into_inner());
        }
        Command::SignIn { username, password } => {
            let reply = client.sign_in(SignInRequest { username, password }).await?;
            println!("{:?}", reply.into_inner());
        }
        Command::SignOut { session_token } => {
            let reply = client.sign_out(SignOutRequest { session_token }).await?;
            println!("{:?}", reply.into_inner());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Result<Command, clap::Error> {
        Cli::try_parse_from(args.split(' ')).map(|cli| cli.command)
    }

    #[test]
    fn should_accept_long_and_short_options() {
        let expected = Command::SignIn { username: "alice".to_owned(), password: "pw".to_owned() };
        assert_eq!(parse("client sign-in --username alice --password pw").unwrap(), expected);
        assert_eq!(parse("client sign-in -u alice -p pw").unwrap(), expected);
    }

    #[test]
    fn should_know_every_command() {
        assert!(matches!(parse("client sign-up -u a -p b"), Ok(Command::SignUp { .. })));
        assert!(matches!(parse("client sign-out -s token"), Ok(Command::SignOut { .. })));
    }

    #[test]
    fn should_reject_incomplete_input() {
        assert!(parse("client").is_err());
        assert!(parse("client sign-in -u alice").is_err());
        assert!(parse("client dance").is_err());
    }
}
