use sqlx::SqlitePool;
use thiserror::Error;
use uuid::Uuid;

use crate::upload::repo::{RepoError, SQLiteUploadRepo, new_sqlite_upload_repo};

pub struct UploadService {
    pub repo: SQLiteUploadRepo,
}

pub fn new_upload_service(pool: SqlitePool) -> UploadService {
    UploadService {
        repo: new_sqlite_upload_repo(pool),
    }
}

#[derive(Debug, Error)]
pub enum UploadError {
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
}

impl UploadService {
    pub async fn init_upload(
        &self,
        user_id: &str,
        filesize: &i64,
        filehash: &str,
        filename: &str,
    ) -> Result<String, UploadError> {
        let upload_id = Uuid::new_v4().to_string();
        self.repo
            .insert_new_upload_record(&upload_id, user_id, filesize, filehash, filename)
            .await?;
        Ok(upload_id)
    }

    pub async fn cancel_upload(&self, user_id: &str, upload_id: &str) -> Result<(), UploadError> {
        self.repo.cancel_upload_record(upload_id, user_id).await?;
        Ok(())
    }
}
