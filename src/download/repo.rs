use sqlx::PgPool;

pub struct PostgresDownloadRepo {
    pool: PgPool,
}

use thiserror::Error;

#[derive(Error, Debug)]
pub enum RepoError {
    #[error("Upload Repo Error: {0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record not found")]
    RecordNotFound,
}

pub fn new_postgres_download_repo(pool: PgPool) -> PostgresDownloadRepo {
    PostgresDownloadRepo { pool }
}

impl PostgresDownloadRepo {
    pub async fn get_file_metadata(
        &self,
        user_id: uuid::Uuid,
        file_id: i32,
    ) -> Result<(uuid::Uuid, String, i64), RepoError> {
        let rec = sqlx::query!(
            "SELECT m.id, f.file_name, f.file_size FROM files f JOIN metadata m ON m.user_id = f.user_id AND m.file_hash = f.file_hash WHERE f.user_id = $1 AND f.id = $2",
            user_id,
            file_id
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((rec.id, rec.file_name, rec.file_size))
    }

    pub async fn get_chunk_count(
        &self,
        metadata_id: uuid::Uuid,
    ) -> Result<(i64, Vec<u8>), RepoError> {
        let rec = sqlx::query!(
            "SELECT salt, chunk_count FROM metadata WHERE id = $1",
            metadata_id
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((rec.chunk_count, rec.salt))
    }

    pub async fn get_file_info(
        &self,
        id: i32,
        user_id: uuid::Uuid,
    ) -> Result<(String, i64), RepoError> {
        let rec = sqlx::query!(
            "SELECT file_name, file_size FROM files WHERE id = $1 AND user_id = $2",
            id,
            user_id
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((rec.file_name, rec.file_size))
    }
}
