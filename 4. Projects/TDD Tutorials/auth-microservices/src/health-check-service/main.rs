use std::{env, error::Error};

use authentication::{auth_client::AuthClient, *};
use tokio::time::{sleep, Duration};
use tonic::transport::{Channel, Endpoint};
use uuid::Uuid;

pub mod authentication {
    tonic::include_proto!("authentication");
}

/// Walks through the whole life of a session, like a real user would.
async fn check(client: &mut AuthClient<Channel>) -> Result<(), Box<dyn Error>> {
    let username = Uuid::new_v4().to_string();
    let password = Uuid::new_v4().to_string();

    let request = SignUpRequest { username: username.clone(), password: password.clone() };
    let reply = client.sign_up(request).await?.into_inner();
    expect_success("sign up", reply.status_code())?;

    let reply = client.sign_in(SignInRequest { username, password }).await?.into_inner();
    expect_success("sign in", reply.status_code())?;

    let request = SignOutRequest { session_token: reply.session_token };
    let reply = client.sign_out(request).await?.into_inner();
    expect_success("sign out", reply.status_code())
}

fn expect_success(step: &str, status: StatusCode) -> Result<(), Box<dyn Error>> {
    match status {
        StatusCode::Success => Ok(()),
        other => Err(format!("{step} returned {other:?}").into()),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let host = env::var("AUTH_SERVICE_HOST_NAME").unwrap_or("[::1]".to_owned());
    let channel = Endpoint::from_shared(format!("http://{host}:50051"))?
        .timeout(Duration::from_secs(5))
        .connect_lazy();
    let mut client = AuthClient::new(channel);

    loop {
        match check(&mut client).await {
            Ok(()) => println!("HEALTHY"),
            Err(error) => println!("UNHEALTHY: {error}"),
        }
        sleep(Duration::from_secs(3)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use authentication::auth_server::{Auth, AuthServer};
    use tokio_stream::wrappers::TcpListenerStream;
    use tonic::{Request, Response, Status};

    #[derive(Clone, Copy)]
    enum Mode {
        Healthy,
        RejectsSignIn,
        Crashes,
    }

    struct FakeAuth(Mode);

    #[tonic::async_trait]
    impl Auth for FakeAuth {
        async fn sign_up(
            &self,
            _: Request<SignUpRequest>,
        ) -> Result<Response<SignUpResponse>, Status> {
            match self.0 {
                Mode::Crashes => Err(Status::internal("boom")),
                _ => Ok(Response::new(SignUpResponse { status_code: StatusCode::Success.into() })),
            }
        }

        async fn sign_in(
            &self,
            _: Request<SignInRequest>,
        ) -> Result<Response<SignInResponse>, Status> {
            let status = match self.0 {
                Mode::RejectsSignIn => StatusCode::Failure,
                _ => StatusCode::Success,
            };
            Ok(Response::new(SignInResponse { status_code: status.into(), ..Default::default() }))
        }

        async fn sign_out(
            &self,
            _: Request<SignOutRequest>,
        ) -> Result<Response<SignOutResponse>, Status> {
            Ok(Response::new(SignOutResponse { status_code: StatusCode::Success.into() }))
        }
    }

    async fn client_for(mode: Mode) -> AuthClient<Channel> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(
            tonic::transport::Server::builder()
                .add_service(AuthServer::new(FakeAuth(mode)))
                .serve_with_incoming(TcpListenerStream::new(listener)),
        );
        AuthClient::connect(format!("http://{address}")).await.unwrap()
    }

    #[tokio::test]
    async fn healthy_service_should_pass() {
        assert!(check(&mut client_for(Mode::Healthy).await).await.is_ok());
    }

    #[tokio::test]
    async fn failed_step_should_be_named() {
        let error = check(&mut client_for(Mode::RejectsSignIn).await).await.unwrap_err();
        assert_eq!(error.to_string(), "sign in returned Failure");
    }

    #[tokio::test]
    async fn crashed_call_should_be_an_error() {
        let error = check(&mut client_for(Mode::Crashes).await).await.unwrap_err();
        assert!(error.to_string().contains("boom"), "{error}");
    }
}
