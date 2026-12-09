use sqlx::SqlitePool;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RepoError {
    #[error("Upload Repo Error: {0}")]
    InternalRepoError(#[from] sqlx::Error),
}

pub struct SQLiteUploadRepo {
    pool: SqlitePool,
}

pub fn new_sqlite_upload_repo(pool: SqlitePool) -> SQLiteUploadRepo {
    SQLiteUploadRepo { pool }
}

impl SQLiteUploadRepo {
    pub async fn insert_new_upload_record(
        &self,
        upload_id: &str,
        user_id: &str,
        filesize: &i64,
        filehash: &str,
        filename: &str,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO UPLOAD(upload_id, user_id, filesize, filehash, filename) VALUES (?,?,?,?,?)",
            upload_id,
            user_id,
            filesize,
            filehash,
            filename,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }
}
