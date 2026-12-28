use crate::{AppState, routers::AuthenticatedUser, upload::service::UploadError::RecNotFound};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Response, StatusCode, header},
    response::IntoResponse,
};
use bytes::Bytes;
use chrono::format::parse;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::upload::service::UploadError;

#[derive(Deserialize)]
pub struct NewUploadRequest {
    pub filehash: String,
    pub filesize: i64,
    pub filename: String,
}

#[derive(Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Upload(#[from] UploadError),
    #[error("invalid content type")]
    InvalidContentType,
    #[error("invalid content length")]
    InvalidContentLength,
    #[error("missing content digest")]
    MissingDigest,
    #[error("missing offset")]
    MissingOffset,
}

#[derive(Serialize)]
pub struct NewUploadResponse {
    pub upload_id: String,
}

pub async fn init_upload(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Json(payload): Json<NewUploadRequest>,
) -> Result<Json<NewUploadResponse>, ApiError> {
    let upload_id = state
        .upload
        .init_upload(
            &user.user_id,
            &payload.filesize,
            &payload.filehash,
            &payload.filename,
        )
        .await?;

    Ok(Json(NewUploadResponse { upload_id }))
}

pub async fn cancel_upload(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(upload_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .upload
        .cancel_upload(&user.user_id, &upload_id)
        .await?;
    Ok(StatusCode::OK)
}

pub async fn add_chunk(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(upload_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::InvalidContentType)?;

    if content_type != "application/octet-stream" {
        return Err(ApiError::InvalidContentType);
    }

    let content_digest = headers
        .get("content-digest")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::MissingDigest)?;

    let offset = headers
        .get("x-chunk-offset")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .ok_or(ApiError::MissingOffset)?;

    let chunk_data: &[u8] = &body;

    let id = state
        .upload
        .validate_chunk(chunk_data.len() as u64, offset, &upload_id, &user.user_id)
        .await?;

    state
        .upload
        .insert_chunk(
            &upload_id,
            &user.user_id,
            chunk_data,
            content_digest,
            id as i32,
        )
        .await?;
    Ok(StatusCode::OK)
}

pub async fn finish_upload(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(upload_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .upload
        .finish_upload(&user.user_id, &upload_id)
        .await?;
    Ok(StatusCode::OK)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let (status, message) = match &self {
            ApiError::Upload(
                UploadError::Repository(_)
                | UploadError::ChaCha20Error
                | UploadError::FileInsertionError(_),
            ) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),

            ApiError::Upload(RecNotFound) => (StatusCode::NOT_FOUND, String::from("unauthorized")),

            _ => (StatusCode::BAD_REQUEST, String::from(self.to_string())),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
