use std::sync::Mutex;

mod auth;
mod sessions;
mod users;

use auth::{server, AuthService};
use sessions::{RedisSessions, Sessions, SessionsImpl};
use users::UsersImpl;

const SESSION_TTL_SECONDS: u64 = 60 * 60;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let sessions: Box<dyn Sessions> = match std::env::var("REDIS_URL") {
        Ok(url) => Box::new(RedisSessions::connect(&url, SESSION_TTL_SECONDS).await?),
        Err(_) => {
            println!("REDIS_URL is not set: sessions will be lost on restart");
            Box::new(SessionsImpl::default())
        }
    };
    let auth_service = AuthService::new(Box::new(Mutex::new(UsersImpl::default())), sessions);

    println!("auth service listening on port 50051");
    tonic::transport::Server::builder()
        .add_service(server(auth_service))
        .serve("[::]:50051".parse()?)
        .await?;

    Ok(())
}
