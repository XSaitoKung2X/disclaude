use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;

use crate::core::fsutil::{ensure_private_dir, write_private_atomic};
use crate::core::paths::Paths;
use crate::core::time::now_ms;

pub const CODE_TTL_MS: u64 = 60_000;
const MAX_CODES: usize = 32;
const MAX_SESSIONS: usize = 64;

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("system random source");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub struct AuthState {
    port: u16,
    token: String,
    codes: Mutex<HashMap<String, u64>>,
    sessions: Mutex<HashMap<String, String>>,
}

impl AuthState {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            token: random_hex(32),
            codes: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn write_token(&self, paths: &Paths) -> Result<()> {
        ensure_private_dir(&paths.state_dir)?;
        write_private_atomic(&paths.token_file(), self.token.as_bytes())
    }

    pub fn cookie_name(&self) -> String {
        format!("disclaude_session_{}", self.port)
    }

    pub fn check_bearer(&self, header: Option<&str>) -> bool {
        header
            .and_then(|h| h.strip_prefix("Bearer "))
            .is_some_and(|t| constant_time_eq(t.trim(), &self.token))
    }

    pub fn issue_code(&self) -> String {
        let now = now_ms();
        let mut codes = self.codes.lock().unwrap_or_else(|e| e.into_inner());
        codes.retain(|_, expires| *expires > now);
        if codes.len() >= MAX_CODES
            && let Some(oldest) = codes.iter().min_by_key(|(_, e)| **e).map(|(c, _)| c.clone())
        {
            codes.remove(&oldest);
        }
        let code = random_hex(16);
        codes.insert(code.clone(), now + CODE_TTL_MS);
        code
    }

    pub fn redeem_code(&self, code: &str, now: u64) -> Option<String> {
        let expires = self
            .codes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(code)?;
        if expires <= now {
            return None;
        }
        let session = random_hex(32);
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if sessions.len() >= MAX_SESSIONS
            && let Some(any) = sessions.keys().next().cloned()
        {
            sessions.remove(&any);
        }
        sessions.insert(session.clone(), random_hex(32));
        Some(session)
    }

    pub fn csrf_for(&self, session: &str) -> Option<String> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(session)
            .cloned()
    }

    pub fn session_from_cookie(&self, cookie_header: Option<&str>) -> Option<String> {
        let name = self.cookie_name();
        let value = cookie_header?
            .split(';')
            .filter_map(|part| part.trim().split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.to_string())?;
        self.csrf_for(&value).map(|_| value)
    }

    pub fn expire_code_for_test(&self, code: &str) {
        if let Some(expires) = self.codes.lock().unwrap_or_else(|e| e.into_inner()).get_mut(code) {
            *expires = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_single_use_and_expire() {
        let auth = AuthState::new(1);
        let code = auth.issue_code();
        let session = auth.redeem_code(&code, now_ms()).unwrap();
        assert!(auth.redeem_code(&code, now_ms()).is_none());
        let cookie = format!("a=b; {}={session}", auth.cookie_name());
        assert_eq!(auth.session_from_cookie(Some(&cookie)), Some(session));
        let late = auth.issue_code();
        assert!(auth.redeem_code(&late, now_ms() + CODE_TTL_MS + 1).is_none());
    }

    #[test]
    fn bearer_requires_exact_token() {
        let auth = AuthState::new(1);
        let token = auth.token.clone();
        assert!(auth.check_bearer(Some(&format!("Bearer {token}"))));
        assert!(!auth.check_bearer(Some("Bearer wrong")));
        assert!(!auth.check_bearer(Some(&token)));
        assert!(!auth.check_bearer(None));
    }
}
