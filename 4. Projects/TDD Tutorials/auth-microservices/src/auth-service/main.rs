use std::sync::Mutex;

mod auth;
mod sessions;
mod users;

use auth::{server, AuthService};
use sessions::SessionsImpl;
use users::UsersImpl;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let auth_service = AuthService::new(
        Box::new(Mutex::new(UsersImpl::default())),
        Box::new(Mutex::new(SessionsImpl::default())),
    );

    println!("auth service listening on port 50051");
    tonic::transport::Server::builder()
        .add_service(server(auth_service))
        .serve("[::]:50051".parse()?)
        .await?;

    Ok(())
}
