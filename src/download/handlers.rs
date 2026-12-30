use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{Response, StatusCode, header},
    response::IntoResponse,
};
use serde_json::json;
use thiserror::Error;

use crate::{
    AppState,
    download::{repo::RepoError, service::DownloadError},
    routers::AuthenticatedUser,
};

#[derive(Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Download(#[from] DownloadError),
    #[error(transparent)]
    ParseErrors(#[from] std::num::ParseIntError),
    #[error(transparent)]
    HandlerError(#[from] axum::http::Error),
}

pub async fn download_file(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(file_id): Path<String>,
) -> Result<Response<Body>, ApiError> {
    let (body, filename, filesize) = state
        .download
        .download_file(&user.user_id, file_id.parse::<i32>()?)
        .await?;

    let res = Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CONTENT_LENGTH, filesize.to_string())
        .body(Body::from_stream(body))?;

    Ok(res)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let (status, message) = match &self {
            ApiError::Download(DownloadError::Repository(RepoError::RecordNotFound)) => {
                (StatusCode::NOT_FOUND, String::from("file not found"))
            }
            ApiError::Download(
                DownloadError::Repository(_)
                | DownloadError::ChaCha20Error
                | DownloadError::IOError(_),
            ) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),

            _ => (StatusCode::BAD_REQUEST, self.to_string()),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
