use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::env;
use thiserror::Error;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(PartialEq, Eq)]
pub enum TokenType {
    AccessToken,
    RefreshToken,
}

#[derive(Debug, Serialize, Deserialize)]
struct JWTClaims {
    toktype: TokenType,
    exp: i64,
    iat: i64,
    iss: String,
    sub: String,
    jti: String,
}

fn get_encoding_secret_key() -> Result<EncodingKey, JWTError> {
    dotenvy::dotenv().ok();
    let secret = env::var("JWT_SECRET_KEY").expect("JWT secret key must be set");
    let key = EncodingKey::from_secret(secret.as_ref())?;
    Ok(key)
}

fn get_decoding_secret_key() -> Result<DecodingKey, JWTError> {
    dotenvy::dotenv().ok();
    let secret = env::var("JWT_SECRET_KEY").expect("JWT secret key must be set");
    let key = DecodingKey::from_secret(secret.as_ref())?;
    Ok(key)
}

#[derive(Debug, Error)]
pub enum JWTError {
    #[error("Can't get secret key")]
    UninitializedSecretKey(#[from] jsonwebtoken::errors::Error),
    #[error("Invalid Credentials")]
    InvalidJWT(jsonwebtoken::errors::Error),
    #[error("invalid token type")]
    InvalidTokType,
}

pub fn encode_jwt(user_id: &str, seconds: i64, toktype: TokenType) -> Result<String, JWTError> {
    let key = get_encoding_secret_key()?;
    let now = Utc::now().timestamp();
    let exp = now + seconds;
    let claims = &JWTClaims {
        toktype: toktype,
        iat: now,
        exp: exp,
        sub: user_id.to_string(),
        iss: String::from("pearl"),
        jti: uuid::Uuid::new_v4().to_string(),
    };

    let token = encode(&Header::default(), claims, &key)?;
    Ok(token)
}

pub fn decode_jwt(token: &str, toktype: TokenType) -> Result<String, JWTError> {
    let key = get_decoding_secret_key()?;
    let b = decode::<JWTClaims>(token, &key, &Validation::new(Algorithm::HS256))
        .map_err(JWTError::InvalidJWT)?;
    if toktype != b.claims.toktype {
        return Err(JWTError::InvalidTokType);
    }
    Ok(b.claims.sub.to_string())
}
