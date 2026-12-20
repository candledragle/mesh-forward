use crate::model::AuthFile;
use crate::store::Store;
use anyhow::{anyhow, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rand::rngs::OsRng;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Sessions {
    inner: Arc<Mutex<HashSet<String>>>,
}

impl Sessions {
    pub fn insert(&self) -> String {
        let token = format!("{:032x}", rand::random::<u128>());
        self.inner.lock().unwrap().insert(token.clone());
        token
    }

    pub fn contains(&self, token: &str) -> bool {
        self.inner.lock().unwrap().contains(token)
    }

    pub fn remove(&self, token: &str) {
        self.inner.lock().unwrap().remove(token);
    }
}

pub fn hash_password(password: &str) -> Result<String> {
    if password.len() < 6 {
        return Err(anyhow!("密码至少 6 位"));
    }
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!(e.to_string()))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn password_is_set(store: &Store) -> Result<bool> {
    Ok(store.load_auth()?.is_some())
}

pub fn set_password(store: &Store, password: &str) -> Result<()> {
    let auth = AuthFile {
        password_hash: hash_password(password)?,
    };
    store.save_auth(&auth)
}

pub fn check_password(store: &Store, password: &str) -> Result<bool> {
    match store.load_auth()? {
        Some(auth) => Ok(verify_password(password, &auth.password_hash)),
        None => Ok(false),
    }
}
