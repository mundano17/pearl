use sqlx::PgPool;
use thiserror::Error;

use crate::search::repo::{PostgresSearchRepo, RepoError, new_postgres_search_repo};

pub struct SearchService {
    pub repo: PostgresSearchRepo,
}

pub fn new_search_service(pool: PgPool) -> SearchService {
    SearchService {
        repo: new_postgres_search_repo(pool.clone()),
    }
}

#[derive(Debug, Error)]
pub enum SearchError {
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
    #[error("Invalid UUID: {0}")]
    InvalidUuid(#[from] uuid::Error),
}

impl SearchService {
    pub async fn search_files(
        &self,
        user_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<(i32, String, i64)>, SearchError> {
        let files = self
            .repo
            .search_files(uuid::Uuid::parse_str(user_id)?, limit, offset)
            .await?;
        Ok(files)
    }
}
