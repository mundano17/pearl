use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{Response, StatusCode},
    response::IntoResponse,
};
use serde_json::json;
use thiserror::Error;

use crate::{
    AppState,
    delete::{repo::RepoError, service::DeleteError},
    routers::AuthenticatedUser,
};

#[derive(Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Delete(#[from] DeleteError),
    #[error(transparent)]
    ParseErrors(#[from] std::num::ParseIntError),
}

pub async fn delete_file(
    State(state): State<AppState>,
    Extension(user): Extension<AuthenticatedUser>,
    Path(file_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .delete
        .delete_file(&user.user_id, file_id.parse::<i32>()?)
        .await?;
    Ok(StatusCode::OK)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let (status, message) = match &self {
            ApiError::Delete(DeleteError::Repository(RepoError::RecordNotFound)) => {
                (StatusCode::NOT_FOUND, String::from("file not found"))
            }
            ApiError::Delete(DeleteError::Repository(_)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),

            _ => (StatusCode::BAD_REQUEST, self.to_string()),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
