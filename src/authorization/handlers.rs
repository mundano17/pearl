use crate::AppState;
use crate::authorization::service::{AuthError, JWTTokens};
use axum::response::{IntoResponse, Response};
use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Credentials {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct RotateRequest {
    pub refresh_token: String,
}

pub async fn register(
    State(state): State<AppState>,
    Json(payload): Json<Credentials>,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .register(&payload.email, &payload.password)
        .await?;
    Ok(StatusCode::CREATED)
}

pub async fn login(
    State(state): State<AppState>,
    Json(payload): Json<Credentials>,
) -> Result<Json<JWTTokens>, ApiError> {
    let tokens = state.auth.login(&payload.email, &payload.password).await?;
    Ok(Json(tokens))
}

pub async fn rotate_tokens(
    State(state): State<AppState>,
    Json(payload): Json<RotateRequest>,
) -> Result<Json<JWTTokens>, ApiError> {
    let tokens = state.auth.rotate_tokens(&payload.refresh_token).await?;
    Ok(Json(tokens))
}

#[derive(thiserror::Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Auth(#[from] AuthError),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match &self {
            ApiError::Auth(
                AuthError::EmptyRefreshToken
                | AuthError::InvalidCredentials
                | AuthError::InvalidRefreshToken,
            ) => (StatusCode::UNAUTHORIZED, self.to_string()),

            ApiError::Auth(AuthError::AccountExists) => (StatusCode::CONFLICT, self.to_string()),

            ApiError::Auth(
                AuthError::HashingFailed(_)
                | AuthError::TokenGenerationFailed(_)
                | AuthError::Repository(_),
            ) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
