use crate::{AppState, routers::AuthenticatedUser};
use axum::{
    Extension, Json,
    body::Body,
    extract::State,
    http::{Response, StatusCode},
    response::IntoResponse,
};
use serde::Deserialize;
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

pub async fn init_upload(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Json(payload): Json<NewUploadRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .upload
        .init_upload(
            &user.user_id,
            &payload.filesize,
            &payload.filehash,
            &payload.filename,
        )
        .await?;
    Ok(StatusCode::CREATED)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let (status, message) = match &self {
            ApiError::Upload(UploadError::Repository(_)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
