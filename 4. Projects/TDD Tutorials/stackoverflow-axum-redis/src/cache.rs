use std::{future::Future, sync::Arc, time::Duration};

use async_trait::async_trait;
use redis::{
    aio::{ConnectionManager, ConnectionManagerConfig},
    AsyncCommands, RedisError,
};
use serde::{de::DeserializeOwned, Serialize};

use crate::{
    models::*,
    persistence::{answers_dao::AnswersDao, parse_uuid, questions_dao::QuestionsDao},
};

const TTL_SECONDS: u64 = 60;
const QUESTIONS_KEY: &str = "questions";

#[async_trait]
pub trait Cache: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<String>, RedisError>;
    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), RedisError>;
    async fn delete(&self, key: &str) -> Result<(), RedisError>;
}

/// Wraps the real DAOs and keeps copies of their answers in a cache.
pub struct CachedDao {
    questions: Arc<dyn QuestionsDao>,
    answers: Arc<dyn AnswersDao>,
    cache: Arc<dyn Cache>,
}

impl CachedDao {
    pub fn new(
        questions: Arc<dyn QuestionsDao>,
        answers: Arc<dyn AnswersDao>,
        cache: Arc<dyn Cache>,
    ) -> Self {
        Self { questions, answers, cache }
    }

    /// Returns the cached value, or runs `load` and stores its result.
    async fn get_or_load<T>(
        &self,
        key: &str,
        load: impl Future<Output = Result<T, DBError>> + Send,
    ) -> Result<T, DBError>
    where
        T: Serialize + DeserializeOwned + Send + Sync,
    {
        match self.cache.get(key).await {
            Ok(Some(json)) => {
                if let Ok(value) = serde_json::from_str(&json) {
                    return Ok(value);
                }
            }
            Ok(None) => {}
            Err(error) => log::warn!("cache read failed: {error}"),
        }

        let value = load.await?;
        if let Ok(json) = serde_json::to_string(&value) {
            if let Err(error) = self.cache.set(key, &json, TTL_SECONDS).await {
                log::warn!("cache write failed: {error}");
            }
        }
        Ok(value)
    }

    async fn forget(&self, key: &str) {
        if let Err(error) = self.cache.delete(key).await {
            log::warn!("cache delete failed, '{key}' may be stale for {TTL_SECONDS}s: {error}");
        }
    }
}

pub struct RedisCache {
    connection: ConnectionManager,
}

impl RedisCache {
    pub async fn connect(url: &str) -> Result<Self, RedisError> {
        let config = ConnectionManagerConfig::new()
            .set_connection_timeout(Some(Duration::from_millis(500)))
            .set_response_timeout(Some(Duration::from_millis(500)))
            .set_number_of_retries(1);
        let client = redis::Client::open(url)?;
        let connection = ConnectionManager::new_with_config(client, config).await?;
        Ok(Self { connection })
    }
}

#[async_trait]
impl Cache for RedisCache {
    async fn get(&self, key: &str) -> Result<Option<String>, RedisError> {
        self.connection.clone().get(key).await
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), RedisError> {
        self.connection.clone().set_ex(key, value, ttl_seconds).await
    }

    async fn delete(&self, key: &str) -> Result<(), RedisError> {
        self.connection.clone().del(key).await
    }
}

#[async_trait]
impl QuestionsDao for CachedDao {
    async fn create_question(&self, question: Question) -> Result<QuestionDetail, DBError> {
        let created = self.questions.create_question(question).await?;
        self.forget(QUESTIONS_KEY).await;
        Ok(created)
    }

    async fn delete_question(&self, question_uuid: String) -> Result<(), DBError> {
        let answers_key = answers_key(&question_uuid)?;
        self.questions.delete_question(question_uuid).await?;
        self.forget(QUESTIONS_KEY).await;
        self.forget(&answers_key).await; // the database cascades, so the cache must too
        Ok(())
    }

    async fn get_questions(&self) -> Result<Vec<QuestionDetail>, DBError> {
        self.get_or_load(QUESTIONS_KEY, self.questions.get_questions()).await
    }
}

#[async_trait]
impl AnswersDao for CachedDao {
    async fn create_answer(&self, answer: Answer) -> Result<AnswerDetail, DBError> {
        let created = self.answers.create_answer(answer).await?;
        self.forget(&answers_key(&created.question_uuid)?).await;
        Ok(created)
    }

    async fn delete_answer(&self, answer_uuid: String) -> Result<Option<String>, DBError> {
        let owner = self.answers.delete_answer(answer_uuid).await?;
        if let Some(question_uuid) = &owner {
            self.forget(&answers_key(question_uuid)?).await;
        }
        Ok(owner)
    }

    async fn get_answers(&self, question_uuid: String) -> Result<Vec<AnswerDetail>, DBError> {
        let key = answers_key(&question_uuid)?;
        self.get_or_load(&key, self.answers.get_answers(question_uuid)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeDao;
    use std::{collections::HashMap, sync::Mutex};

    #[derive(Default)]
    struct FakeCache {
        entries: Mutex<HashMap<String, String>>,
        is_down: bool,
    }

    impl FakeCache {
        fn check(&self) -> Result<(), RedisError> {
            if self.is_down { Err(std::io::Error::other("cache is down").into()) } else { Ok(()) }
        }
    }

    #[async_trait]
    impl Cache for FakeCache {
        async fn get(&self, key: &str) -> Result<Option<String>, RedisError> {
            self.check()?;
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }
        async fn set(&self, key: &str, value: &str, _ttl_seconds: u64) -> Result<(), RedisError> {
            self.check()?;
            self.entries.lock().unwrap().insert(key.to_owned(), value.to_owned());
            Ok(())
        }
        async fn delete(&self, key: &str) -> Result<(), RedisError> {
            self.check()?;
            self.entries.lock().unwrap().remove(key);
            Ok(())
        }
    }

    /// Returns the cached DAO and the source behind it, to change data "behind its back".
    fn cached(cache: FakeCache) -> (CachedDao, Arc<FakeDao>) {
        let source = Arc::new(FakeDao::default());
        (CachedDao::new(source.clone(), source.clone(), Arc::new(cache)), source)
    }

    fn question() -> Question {
        Question { title: "T".to_owned(), description: "D".to_owned() }
    }

    fn answer_to(question: &QuestionDetail) -> Answer {
        Answer { question_uuid: question.question_uuid.clone(), content: "C".to_owned() }
    }

    #[tokio::test]
    async fn repeated_reads_should_come_from_the_cache() {
        let (dao, source) = cached(FakeCache::default());
        let q = dao.create_question(question()).await.unwrap();
        assert_eq!(dao.get_questions().await.unwrap().len(), 1);
        assert_eq!(dao.get_answers(q.question_uuid.clone()).await.unwrap().len(), 0);

        source.create_question(question()).await.unwrap();
        source.create_answer(answer_to(&q)).await.unwrap();

        assert_eq!(dao.get_questions().await.unwrap().len(), 1, "should be the cached copy");
        assert_eq!(dao.get_answers(q.question_uuid).await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn writes_should_be_visible_at_once() {
        let (dao, _) = cached(FakeCache::default());
        assert!(dao.get_questions().await.unwrap().is_empty());
        let q = dao.create_question(question()).await.unwrap();
        assert_eq!(dao.get_questions().await.unwrap().len(), 1);

        let id = q.question_uuid.clone();
        assert!(dao.get_answers(id.clone()).await.unwrap().is_empty());
        let a = dao.create_answer(answer_to(&q)).await.unwrap();
        assert_eq!(dao.get_answers(id.clone()).await.unwrap().len(), 1);
        dao.delete_answer(a.answer_uuid).await.unwrap();
        assert!(dao.get_answers(id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn deleting_a_question_should_forget_its_answers() {
        let (dao, _) = cached(FakeCache::default());
        let q = dao.create_question(question()).await.unwrap();
        dao.create_answer(answer_to(&q)).await.unwrap();
        dao.get_answers(q.question_uuid.clone()).await.unwrap();
        dao.get_questions().await.unwrap();

        dao.delete_question(q.question_uuid.clone()).await.unwrap();

        assert!(dao.get_questions().await.unwrap().is_empty());
        assert!(dao.get_answers(q.question_uuid).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn uuid_spelling_should_not_matter() {
        let (dao, _) = cached(FakeCache::default());
        let q = dao.create_question(question()).await.unwrap();
        let shouting = q.question_uuid.to_uppercase();
        assert_ne!(shouting, q.question_uuid);

        assert!(dao.get_answers(shouting.clone()).await.unwrap().is_empty());
        dao.create_answer(answer_to(&q)).await.unwrap();

        assert_eq!(dao.get_answers(shouting).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn everything_should_work_while_the_cache_is_down() {
        let (dao, _) = cached(FakeCache { is_down: true, ..Default::default() });
        let q = dao.create_question(question()).await.unwrap();
        assert_eq!(dao.get_questions().await.unwrap(), vec![q.clone()]);
        dao.delete_question(q.question_uuid).await.unwrap();
        assert!(dao.get_questions().await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "needs a Redis server; run with: cargo test -- --ignored"]
    async fn redis_cache_should_store_and_delete() {
        let cache = RedisCache::connect("redis://127.0.0.1:6379").await.unwrap();
        let key = "test:stackoverflow:round_trip";
        cache.set(key, "value", 5).await.unwrap();
        assert_eq!(cache.get(key).await.unwrap(), Some("value".to_owned()));
        cache.delete(key).await.unwrap();
        assert_eq!(cache.get(key).await.unwrap(), None);
    }
}

/// Parsing first gives every spelling of the same UUID the same key.
fn answers_key(question_uuid: &str) -> Result<String, DBError> {
    Ok(format!("answers:{}", parse_uuid(question_uuid)?))
}
