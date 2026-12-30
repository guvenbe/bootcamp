use std::collections::HashMap;

use uuid::Uuid;

pub trait Sessions {
    fn create_session(&mut self, user_uuid: &str) -> String;
    /// Which user does this token belong to? Other services would call this.
    #[allow(dead_code)]
    fn get_user(&self, session_token: &str) -> Option<String>;
    fn delete_session(&mut self, session_token: &str);
}

#[derive(Default)]
pub struct SessionsImpl {
    token_to_user: HashMap<String, String>,
}

impl Sessions for SessionsImpl {
    fn create_session(&mut self, user_uuid: &str) -> String {
        let token = Uuid::new_v4().to_string();
        self.token_to_user.insert(token.clone(), user_uuid.to_owned());
        token
    }

    fn get_user(&self, session_token: &str) -> Option<String> {
        self.token_to_user.get(session_token).cloned()
    }

    fn delete_session(&mut self, session_token: &str) {
        self.token_to_user.remove(session_token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_should_identify_the_user_until_deleted() {
        let mut sessions = SessionsImpl::default();

        let token = sessions.create_session("alice-id");
        assert_eq!(sessions.get_user(&token), Some("alice-id".to_owned()));

        sessions.delete_session(&token);
        assert_eq!(sessions.get_user(&token), None);
    }

    #[test]
    fn signing_out_on_one_device_should_keep_the_other() {
        let mut sessions = SessionsImpl::default();
        let laptop = sessions.create_session("alice-id");
        let phone = sessions.create_session("alice-id");
        assert_ne!(laptop, phone);

        sessions.delete_session(&laptop);

        assert_eq!(sessions.get_user(&phone), Some("alice-id".to_owned()));
    }
}
