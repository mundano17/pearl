use sqlx::PgPool;
use thiserror::Error;

pub struct PostgresSearchRepo {
    pool: PgPool,
}

#[derive(Error, Debug)]
pub enum RepoError {
    #[error("Upload Repo Error: {0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record not found")]
    RecordNotFound,
}

pub fn new_postgres_search_repo(pool: PgPool) -> PostgresSearchRepo {
    PostgresSearchRepo { pool }
}

impl PostgresSearchRepo {
    pub async fn search_files(
        &self,
        user_id: uuid::Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<(i32, String, i64)>, RepoError> {
        let recs = sqlx::query!(
            "SELECT id, file_name, file_size FROM files WHERE user_id = $1 ORDER BY file_name ASC ,ID ASC LIMIT $2 OFFSET $3",
            user_id,
            limit,
            offset
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(recs
            .into_iter()
            .map(|rec| (rec.id, rec.file_name, rec.file_size))
            .collect())
    }
}
