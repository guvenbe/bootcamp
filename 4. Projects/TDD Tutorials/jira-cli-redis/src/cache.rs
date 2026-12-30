use std::{cell::RefCell, time::Duration};

use anyhow::Result;
use redis::Commands;

use crate::{db::Database, models::DBState};

const KEY: &str = "jira:db_state";
const TTL_SECONDS: u64 = 60;

pub trait Cache {
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

pub struct RedisCache {
    connection: RefCell<redis::Connection>,
}

impl RedisCache {
    pub fn connect(url: &str) -> Result<Self> {
        let timeout = Duration::from_millis(500);
        let connection = redis::Client::open(url)?.get_connection_with_timeout(timeout)?;
        connection.set_read_timeout(Some(timeout))?;
        connection.set_write_timeout(Some(timeout))?;
        Ok(Self { connection: RefCell::new(connection) })
    }
}

impl Cache for RedisCache {
    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.connection.borrow_mut().get(key)?)
    }

    fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<()> {
        Ok(self.connection.borrow_mut().set_ex(key, value, ttl_seconds)?)
    }

    fn delete(&self, key: &str) -> Result<()> {
        Ok(self.connection.borrow_mut().del(key)?)
    }
}

pub struct CachedDatabase<D, C> {
    inner: D,
    cache: C,
}

impl<D: Database, C: Cache> CachedDatabase<D, C> {
    pub fn new(inner: D, cache: C) -> Self {
        Self { inner, cache }
    }
}

impl<D: Database, C: Cache> Database for CachedDatabase<D, C> {
    fn read_db(&self) -> Result<DBState> {
        // A cache error or an unreadable entry counts as a miss.
        if let Ok(Some(json)) = self.cache.get(KEY) {
            if let Ok(state) = serde_json::from_str(&json) {
                return Ok(state);
            }
        }

        let state = self.inner.read_db()?;
        let _ = self.cache.set(KEY, &serde_json::to_string(&state)?, TTL_SECONDS);
        Ok(state)
    }

    fn write_db(&self, db_state: &DBState) -> Result<()> {
        self.inner.write_db(db_state)?; // the source of truth goes first
        let _ = self.cache.delete(KEY);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_utils::MockDB;
    use anyhow::bail;
    use std::{
        cell::Cell,
        collections::HashMap,
    };

    #[derive(Default)]
    struct FakeCache {
        entries: RefCell<HashMap<String, String>>,
        is_down: bool,
    }

    impl Cache for FakeCache {
        fn get(&self, key: &str) -> Result<Option<String>> {
            if self.is_down { bail!("cache is down") }
            Ok(self.entries.borrow().get(key).cloned())
        }
        fn set(&self, key: &str, value: &str, _ttl_seconds: u64) -> Result<()> {
            if self.is_down { bail!("cache is down") }
            self.entries.borrow_mut().insert(key.to_owned(), value.to_owned());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<()> {
            if self.is_down { bail!("cache is down") }
            self.entries.borrow_mut().remove(key);
            Ok(())
        }
    }

    /// Counts how often the slow source is really read.
    struct CountingDB {
        inner: MockDB,
        reads: Cell<u32>,
    }

    impl Database for CountingDB {
        fn read_db(&self) -> Result<DBState> {
            self.reads.set(self.reads.get() + 1);
            self.inner.read_db()
        }
        fn write_db(&self, db_state: &DBState) -> Result<()> {
            self.inner.write_db(db_state)
        }
    }

    fn cached(cache: FakeCache) -> CachedDatabase<CountingDB, FakeCache> {
        CachedDatabase::new(CountingDB { inner: MockDB::new(), reads: Cell::new(0) }, cache)
    }

    #[test]
    fn second_read_should_come_from_the_cache() {
        let db = cached(FakeCache::default());
        let first = db.read_db().unwrap();
        let second = db.read_db().unwrap();
        assert_eq!(first, second);
        assert_eq!(db.inner.reads.get(), 1);
    }

    #[test]
    fn read_after_write_should_return_the_new_state() {
        let db = cached(FakeCache::default());
        let mut state = db.read_db().unwrap();
        state.last_item_id = 42;
        db.write_db(&state).unwrap();
        assert_eq!(db.read_db().unwrap().last_item_id, 42);
    }

    #[test]
    fn corrupt_cache_entry_should_be_ignored() {
        let db = cached(FakeCache::default());
        db.cache.set(KEY, "not json", 60).unwrap();
        assert!(db.read_db().is_ok());
    }

    #[test]
    fn everything_should_work_while_the_cache_is_down() {
        let db = cached(FakeCache { is_down: true, ..Default::default() });
        let mut state = db.read_db().unwrap();
        state.last_item_id = 42;
        db.write_db(&state).unwrap();
        assert_eq!(db.read_db().unwrap().last_item_id, 42);
    }

    #[test]
    #[ignore = "needs a Redis server; run with: cargo test -- --ignored"]
    fn redis_cache_should_store_and_delete() {
        let cache = RedisCache::connect("redis://127.0.0.1:6379").unwrap();
        let key = "jira:test:round_trip";

        cache.set(key, "value", 5).unwrap();
        assert_eq!(cache.get(key).unwrap(), Some("value".to_owned()));

        cache.delete(key).unwrap();
        assert_eq!(cache.get(key).unwrap(), None);
    }
}
