use std::sync::Mutex;

use tonic::{Request, Response, Status};

use crate::{sessions::Sessions, users::Users};
use authentication::{
    auth_server::{Auth, AuthServer},
    *,
};

pub mod authentication {
    tonic::include_proto!("authentication");
}

/// Wraps the service in the generated code that speaks gRPC.
pub fn server(service: AuthService) -> AuthServer<AuthService> {
    AuthServer::new(service)
}

pub struct AuthService {
    users: Box<Mutex<dyn Users + Send>>,
    sessions: Box<dyn Sessions>,
}

impl AuthService {
    pub fn new(users: Box<Mutex<dyn Users + Send>>, sessions: Box<dyn Sessions>) -> Self {
        Self { users, sessions }
    }
}

/// Without the session store nobody can be authenticated, so refuse the call.
fn unavailable(error: Box<dyn std::error::Error + Send + Sync>) -> Status {
    eprintln!("session store failed: {error}");
    Status::unavailable("session store is unavailable")
}

#[tonic::async_trait]
impl Auth for AuthService {
    async fn sign_up(
        &self,
        request: Request<SignUpRequest>,
    ) -> Result<Response<SignUpResponse>, Status> {
        let SignUpRequest { username, password } = request.into_inner();

        let created = self
            .users
            .lock()
            .expect("lock should not be poisoned")
            .create_user(username, password);

        let status = if created.is_ok() { StatusCode::Success } else { StatusCode::Failure };
        Ok(Response::new(SignUpResponse { status_code: status.into() }))
    }

    async fn sign_in(
        &self,
        request: Request<SignInRequest>,
    ) -> Result<Response<SignInResponse>, Status> {
        let SignInRequest { username, password } = request.into_inner();

        let user_uuid = self
            .users
            .lock()
            .expect("lock should not be poisoned")
            .get_user_uuid(username, password);

        let Some(user_uuid) = user_uuid else {
            return Ok(Response::new(SignInResponse {
                status_code: StatusCode::Failure.into(),
                ..Default::default()
            }));
        };

        let session_token =
            self.sessions.create_session(&user_uuid).await.map_err(unavailable)?;

        Ok(Response::new(SignInResponse {
            status_code: StatusCode::Success.into(),
            user_uuid,
            session_token,
        }))
    }

    async fn sign_out(
        &self,
        request: Request<SignOutRequest>,
    ) -> Result<Response<SignOutResponse>, Status> {
        self.sessions
            .delete_session(&request.into_inner().session_token)
            .await
            .map_err(unavailable)?;

        Ok(Response::new(SignOutResponse { status_code: StatusCode::Success.into() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sessions::SessionsImpl, users::UsersImpl};

    fn service() -> AuthService {
        AuthService::new(
            Box::new(Mutex::new(UsersImpl::default())),
            Box::new(SessionsImpl::default()),
        )
    }

    async fn sign_up(service: &AuthService, username: &str, password: &str) -> StatusCode {
        let request = SignUpRequest { username: username.to_owned(), password: password.to_owned() };
        service.sign_up(Request::new(request)).await.unwrap().into_inner().status_code()
    }

    async fn sign_in(service: &AuthService, username: &str, password: &str) -> SignInResponse {
        let request = SignInRequest { username: username.to_owned(), password: password.to_owned() };
        service.sign_in(Request::new(request)).await.unwrap().into_inner()
    }

    async fn user_of(service: &AuthService, token: &str) -> Option<String> {
        service.sessions.get_user(token).await.unwrap()
    }

    #[tokio::test]
    async fn sign_up_should_fail_for_a_taken_username() {
        let service = service();
        assert_eq!(sign_up(&service, "alice", "secret").await, StatusCode::Success);
        assert_eq!(sign_up(&service, "alice", "other").await, StatusCode::Failure);
    }

    #[tokio::test]
    async fn sign_in_should_fail_the_same_way_for_any_bad_credentials() {
        let service = service();
        sign_up(&service, "alice", "secret").await;

        let wrong_password = sign_in(&service, "alice", "wrong").await;
        let unknown_user = sign_in(&service, "bob", "secret").await;

        assert_eq!(wrong_password.status_code(), StatusCode::Failure);
        assert_eq!(wrong_password.session_token, "");
        assert_eq!(wrong_password, unknown_user);
    }

    #[tokio::test]
    async fn sign_in_should_open_a_session() {
        let service = service();
        sign_up(&service, "alice", "secret").await;

        let reply = sign_in(&service, "alice", "secret").await;

        assert_eq!(reply.status_code(), StatusCode::Success);
        assert_eq!(user_of(&service, &reply.session_token).await, Some(reply.user_uuid));
    }

    #[tokio::test]
    async fn sign_out_should_end_the_session() {
        let service = service();
        sign_up(&service, "alice", "secret").await;
        let session_token = sign_in(&service, "alice", "secret").await.session_token;

        let request = Request::new(SignOutRequest { session_token: session_token.clone() });
        let reply = service.sign_out(request).await.unwrap().into_inner();

        assert_eq!(reply.status_code(), StatusCode::Success);
        assert_eq!(user_of(&service, &session_token).await, None);
    }

    #[tokio::test]
    async fn should_work_through_the_generated_client() {
        let mut client = auth_client::AuthClient::new(server(service()));
        let (username, password) = ("alice".to_owned(), "secret".to_owned());

        let request = SignUpRequest { username: username.clone(), password: password.clone() };
        client.sign_up(request).await.unwrap();
        let reply = client.sign_in(SignInRequest { username, password }).await.unwrap();

        assert_eq!(reply.into_inner().status_code(), StatusCode::Success);
    }

    struct BrokenSessions;

    #[tonic::async_trait]
    impl Sessions for BrokenSessions {
        async fn create_session(&self, _: &str) -> crate::sessions::SessionResult<String> {
            Err("down".into())
        }
        async fn get_user(&self, _: &str) -> crate::sessions::SessionResult<Option<String>> {
            Err("down".into())
        }
        async fn delete_session(&self, _: &str) -> crate::sessions::SessionResult<()> {
            Err("down".into())
        }
    }

    #[tokio::test]
    async fn sign_in_should_be_refused_without_a_session_store() {
        let users = Box::new(Mutex::new(UsersImpl::default()));
        let service = AuthService::new(users, Box::new(BrokenSessions));
        sign_up(&service, "alice", "secret").await;

        let request = SignInRequest { username: "alice".to_owned(), password: "secret".to_owned() };
        let status = service.sign_in(Request::new(request)).await.unwrap_err();

        assert_eq!(status.code(), tonic::Code::Unavailable);
        assert!(!status.message().contains("down"), "internal details should stay private");
    }
}
