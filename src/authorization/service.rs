use crate::authorization::jwt::{self, JWTError, decode_jwt, encode_jwt};
use crate::authorization::repo::{PostgresAuthRepo, RepoError, new_postgres_auth_repo};
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier},
};
use password_hash::SaltString;
use rand_core::OsRng;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use thiserror::Error;

use crate::authorization::service::AuthError::{InvalidCredentials, InvalidRefreshToken};
use serde::Serialize;

pub struct AuthService {
    pub repo: PostgresAuthRepo,
}

pub fn new_auth_service(pool: PgPool) -> AuthService {
    AuthService {
        repo: new_postgres_auth_repo(pool),
    }
}

#[derive(Serialize)]
pub struct JWTTokens {
    pub access_token: String,
    pub refresh_token: String,
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);

    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

impl AuthService {
    pub async fn register(&self, email: &str, secret: &str) -> Result<(), AuthError> {
        let hashed_password: String = hash_password(secret).map_err(AuthError::HashingFailed)?;
        let res = self.repo.create_user(email, &hashed_password).await;
        match res {
            Ok(()) => Ok(()),
            Err(err) => match err {
                RepoError::AlreadyExists => Err(AuthError::AccountExists),
                _ => Err(AuthError::Repository(err)),
            },
        }
    }

    pub async fn login(&self, email: &str, secret: &str) -> Result<JWTTokens, AuthError> {
        let hashed_password = self
            .repo
            .get_hashed_password(email)
            .await?
            .ok_or_else(|| InvalidCredentials)?;
        let parsed_hash = PasswordHash::new(&hashed_password).map_err(AuthError::HashingFailed)?;
        Argon2::default()
            .verify_password(secret.as_bytes(), &parsed_hash)
            .map_err(|_| AuthError::InvalidCredentials)?;

        let user_id = self.repo.get_user_id(email, &hashed_password).await?;
        let access_token = encode_jwt(&user_id, 15 * 60, jwt::TokenType::AccessToken)?;
        let refresh_token = encode_jwt(&user_id, 7 * 24 * 60 * 60, jwt::TokenType::RefreshToken)?;
        let hashed_refresh_token = hex::encode(Sha256::digest(refresh_token.as_bytes()));
        let uid =
            uuid::Uuid::parse_str(user_id.as_str()).map_err(|_| AuthError::InvalidCredentials)?;
        self.repo
            .add_refresh_token(&hashed_refresh_token, uid)
            .await?;

        Ok(JWTTokens {
            access_token,
            refresh_token,
        })
    }

    pub async fn rotate_tokens(&self, refresh_token: &str) -> Result<JWTTokens, AuthError> {
        if refresh_token.is_empty() {
            return Err(AuthError::EmptyRefreshToken);
        }

        let user_id = decode_jwt(refresh_token, jwt::TokenType::RefreshToken)
            .map_err(|_| AuthError::InvalidRefreshToken)?;

        let hashed_refresh_token = hex::encode(Sha256::digest(refresh_token.as_bytes()));
        let new_refresh_token =
            encode_jwt(&user_id, 7 * 24 * 60 * 60, jwt::TokenType::RefreshToken)?;
        let new_hashed_refresh_token = hex::encode(Sha256::digest(new_refresh_token.as_bytes()));

        let uid =
            uuid::Uuid::parse_str(user_id.as_str()).map_err(|_| AuthError::InvalidCredentials)?;
        match self
            .repo
            .rotate_refresh_token(uid, &hashed_refresh_token, &new_hashed_refresh_token)
            .await?
        {
            0 => Err(InvalidRefreshToken),
            _ => {
                let access_token = encode_jwt(&user_id, 15 * 60, jwt::TokenType::AccessToken)?;
                Ok(JWTTokens {
                    access_token,
                    refresh_token: new_refresh_token,
                })
            }
        }
    }
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Account already exists")]
    AccountExists,

    #[error("Empty refresh token")]
    EmptyRefreshToken,

    #[error("Invalid credentials")]
    InvalidCredentials,

    #[error("Invalid credentials")]
    InvalidRefreshToken,

    #[error("Password hashing failed")]
    HashingFailed(argon2::password_hash::Error),

    #[error("Token generation failed")]
    TokenGenerationFailed(#[from] JWTError),

    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
}
