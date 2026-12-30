use axum::{
    Extension, Json,
    body::Body,
    extract::{Query, State},
    http::{Response, StatusCode},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::{
    AppState,
    routers::AuthenticatedUser,
    search::{repo::RepoError, service::SearchError},
};

#[derive(Error, Debug)]
pub enum ApiError {
    #[error(transparent)]
    Search(#[from] SearchError),
    #[error(transparent)]
    ParseErrors(#[from] std::num::ParseIntError),
}

#[derive(Debug, Deserialize)]
pub struct SearchParams {
    #[serde(default = "default_offset")]
    pub offset: u64,
    #[serde(default = "default_limit")]
    pub limit: u64,
}
fn default_offset() -> u64 {
    0
}
fn default_limit() -> u64 {
    20
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SearchResponse {
    id: i32,
    file_name: String,
    file_size: i64,
}

pub async fn search_file(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
    Extension(user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<SearchResponse>>, ApiError> {
    let rec = state
        .search
        .search_files(
            &user.user_id,
            params.limit.clamp(0, 100) as i64,
            params.offset as i64,
        )
        .await?;

    let rows = rec
        .into_iter()
        .map(|(id, file_name, file_size)| SearchResponse {
            id,
            file_name,
            file_size,
        })
        .collect::<Vec<SearchResponse>>();

    Ok(Json(rows))
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response<Body> {
        let (status, message) = match &self {
            ApiError::Search(SearchError::Repository(RepoError::RecordNotFound)) => {
                (StatusCode::NOT_FOUND, String::from("file not found"))
            }
            ApiError::Search(SearchError::Repository(_)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                String::from("internal server error"),
            ),

            _ => (StatusCode::BAD_REQUEST, self.to_string()),
        };

        (status, Json(json!({ "error": message }))).into_response()
    }
}
