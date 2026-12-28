use crate::{AppState, routers::AuthenticatedUser};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{Response, StatusCode},
    response::IntoResponse,
};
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

#[derive(Deserialize)]
pub struct NewChunkRequest {
    pub chunk_data: Vec<u8>,
    pub chunk_hash: String,
    pub offset: u64,
}

pub async fn add_chunk(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(upload_id): Path<String>,
    Json(chunk): Json<NewChunkRequest>,
) -> Result<StatusCode, ApiError> {
    let id = state
        .upload
        .validate_chunk(chunk.chunk_data.len() as u64, chunk.offset, &upload_id)
        .await?;

    state
        .upload
        .insert_chunk(
            &upload_id,
            &user.user_id,
            &chunk.chunk_data,
            &chunk.chunk_hash,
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
            ApiError::Upload(UploadError::UUIDError(_)) => (
                StatusCode::BAD_REQUEST,
                String::from("Upload ID is invalid"),
            ),
            ApiError::Upload(UploadError::InvalidChunkHash) => (
                StatusCode::BAD_REQUEST,
                String::from("blob hash and chunk hash are not equal"),
            ),
            ApiError::Upload(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
