use std::{collections::HashMap, error::Error, sync::Mutex, time::Duration};

use redis::{
    aio::{ConnectionManager, ConnectionManagerConfig},
    AsyncCommands,
};

use uuid::Uuid;

pub type SessionResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[tonic::async_trait]
pub trait Sessions: Send + Sync {
    async fn create_session(&self, user_uuid: &str) -> SessionResult<String>;
    /// Which user does this token belong to? Other services would call this.
    #[allow(dead_code)]
    async fn get_user(&self, session_token: &str) -> SessionResult<Option<String>>;
    async fn delete_session(&self, session_token: &str) -> SessionResult<()>;
}

/// Keeps sessions in memory. Used when no Redis is configured, and in tests.
#[derive(Default)]
pub struct SessionsImpl {
    token_to_user: Mutex<HashMap<String, String>>,
}

/// Keeps sessions in Redis, where they outlive this process and expire on their own.
pub struct RedisSessions {
    connection: ConnectionManager,
    ttl_seconds: u64,
}

impl RedisSessions {
    pub async fn connect(url: &str, ttl_seconds: u64) -> SessionResult<Self> {
        let config = ConnectionManagerConfig::new()
            .set_connection_timeout(Some(Duration::from_secs(1)))
            .set_response_timeout(Some(Duration::from_secs(1)))
            .set_number_of_retries(1);
        let client = redis::Client::open(url)?;
        let connection = ConnectionManager::new_with_config(client, config).await?;
        Ok(Self { connection, ttl_seconds })
    }
}

fn key(session_token: &str) -> String {
    format!("session:{session_token}")
}

#[tonic::async_trait]
impl Sessions for RedisSessions {
    async fn create_session(&self, user_uuid: &str) -> SessionResult<String> {
        let token = Uuid::new_v4().to_string();
        let mut connection = self.connection.clone();
        let () = connection.set_ex(key(&token), user_uuid, self.ttl_seconds).await?;
        Ok(token)
    }

    async fn get_user(&self, session_token: &str) -> SessionResult<Option<String>> {
        Ok(self.connection.clone().get(key(session_token)).await?)
    }

    async fn delete_session(&self, session_token: &str) -> SessionResult<()> {
        Ok(self.connection.clone().del(key(session_token)).await?)
    }
}

#[tonic::async_trait]
impl Sessions for SessionsImpl {
    async fn create_session(&self, user_uuid: &str) -> SessionResult<String> {
        let token = Uuid::new_v4().to_string();
        self.token_to_user.lock().unwrap().insert(token.clone(), user_uuid.to_owned());
        Ok(token)
    }

    async fn get_user(&self, session_token: &str) -> SessionResult<Option<String>> {
        Ok(self.token_to_user.lock().unwrap().get(session_token).cloned())
    }

    async fn delete_session(&self, session_token: &str) -> SessionResult<()> {
        self.token_to_user.lock().unwrap().remove(session_token);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every implementation must pass the same tests.
    async fn check_contract(sessions: impl Sessions) {
        let laptop = sessions.create_session("alice-id").await.unwrap();
        let phone = sessions.create_session("alice-id").await.unwrap();
        assert_ne!(laptop, phone);
        assert_eq!(sessions.get_user(&laptop).await.unwrap(), Some("alice-id".to_owned()));

        sessions.delete_session(&laptop).await.unwrap();

        assert_eq!(sessions.get_user(&laptop).await.unwrap(), None);
        assert_eq!(sessions.get_user(&phone).await.unwrap(), Some("alice-id".to_owned()));
    }

    #[tokio::test]
    async fn memory_sessions_should_follow_the_contract() {
        check_contract(SessionsImpl::default()).await;
    }

    const TEST_REDIS: &str = "redis://127.0.0.1:6379";

    #[tokio::test]
    #[ignore = "needs a Redis server; run with: cargo test -- --ignored"]
    async fn redis_sessions_should_follow_the_contract() {
        check_contract(RedisSessions::connect(TEST_REDIS, 60).await.unwrap()).await;
    }

    #[tokio::test]
    #[ignore = "needs a Redis server; run with: cargo test -- --ignored"]
    async fn redis_sessions_should_survive_a_restart_and_expire() {
        let before = RedisSessions::connect(TEST_REDIS, 1).await.unwrap();
        let token = before.create_session("alice-id").await.unwrap();
        drop(before);

        let after = RedisSessions::connect(TEST_REDIS, 1).await.unwrap();
        assert_eq!(after.get_user(&token).await.unwrap(), Some("alice-id".to_owned()));

        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        assert_eq!(after.get_user(&token).await.unwrap(), None);
    }
}
