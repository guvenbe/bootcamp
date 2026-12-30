use std::collections::HashMap;

use pbkdf2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Pbkdf2,
};
use rand_core::OsRng;
use uuid::Uuid;

pub trait Users {
    fn create_user(&mut self, username: String, password: String) -> Result<(), String>;
    fn get_user_uuid(&self, username: String, password: String) -> Option<String>;
    fn delete_user(&mut self, user_uuid: String);
}

#[derive(Clone)]
pub struct User {
    user_uuid: String,
    username: String,
    password: String,
}

#[derive(Default)]
pub struct UsersImpl {
    uuid_to_user: HashMap<String, User>,
    username_to_user: HashMap<String, User>,
}

impl Users for UsersImpl {
    fn create_user(&mut self, username: String, password: String) -> Result<(), String> {
        if self.username_to_user.contains_key(&username) {
            return Err("Unable to create user. Username already exists.".to_owned());
        }

        let salt = SaltString::generate(&mut OsRng);
        let hashed_password = Pbkdf2
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| format!("Failed to hash password: {e}"))?
            .to_string();

        let user = User {
            user_uuid: Uuid::new_v4().to_string(),
            username: username.clone(),
            password: hashed_password,
        };
        self.username_to_user.insert(username, user.clone());
        self.uuid_to_user.insert(user.user_uuid.clone(), user);
        Ok(())
    }

    fn get_user_uuid(&self, username: String, password: String) -> Option<String> {
        let user = self.username_to_user.get(&username)?;
        let hash = PasswordHash::new(&user.password).ok()?;
        Pbkdf2.verify_password(password.as_bytes(), &hash).ok()?;
        Some(user.user_uuid.clone())
    }

    fn delete_user(&mut self, user_uuid: String) {
        if let Some(user) = self.uuid_to_user.remove(&user_uuid) {
            self.username_to_user.remove(&user.username);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn users_with_alice() -> UsersImpl {
        let mut users = UsersImpl::default();
        users.create_user("alice".to_owned(), "secret".to_owned()).unwrap();
        users
    }

    #[test]
    fn should_find_user_with_the_right_password() {
        let users = users_with_alice();
        assert!(users.get_user_uuid("alice".to_owned(), "secret".to_owned()).is_some());
    }

    #[test]
    fn should_reject_wrong_password_and_unknown_user() {
        let users = users_with_alice();
        assert_eq!(users.get_user_uuid("alice".to_owned(), "wrong".to_owned()), None);
        assert_eq!(users.get_user_uuid("bob".to_owned(), "secret".to_owned()), None);
    }

    #[test]
    fn should_reject_a_taken_username() {
        let mut users = users_with_alice();
        assert!(users.create_user("alice".to_owned(), "other".to_owned()).is_err());
        assert_eq!(users.uuid_to_user.len(), 1);
    }

    #[test]
    fn should_never_store_the_plain_password() {
        let users = users_with_alice();
        let stored = &users.username_to_user["alice"].password;
        assert!(stored.starts_with("$pbkdf2-sha256$"));
        assert!(!stored.contains("secret"));
    }

    #[test]
    fn should_delete_user() {
        let mut users = users_with_alice();
        let uuid = users.get_user_uuid("alice".to_owned(), "secret".to_owned()).unwrap();
        users.delete_user(uuid);
        assert!(users.uuid_to_user.is_empty());
        assert!(users.username_to_user.is_empty());
    }
}
