use thiserror::Error;

pub struct PostgresDeleteRepo {}

#[derive(Error, Debug)]
pub enum RepoError {
    #[error("Upload Repo Error: {0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record not found")]
    RecordNotFound,
}

impl PostgresDeleteRepo {
    pub async fn delete_file(
        &self,
        exec: &mut sqlx::PgConnection,
        user_id: uuid::Uuid,
        file_id: i32,
    ) -> Result<String, RepoError> {
        let result = sqlx::query!(
            "DELETE FROM files WHERE id = $1 AND user_id = $2 RETURNING file_hash",
            file_id,
            user_id
        )
        .fetch_one(exec)
        .await;

        match result {
            Ok(re) => Ok(re.file_hash),
            Err(sqlx::Error::RowNotFound) => Err(RepoError::RecordNotFound),
            Err(e) => Err(RepoError::InternalRepoError(e)),
        }
    }

    pub async fn delete_metadata(
        &self,
        exec: &mut sqlx::PgConnection,
        user_id: uuid::Uuid,
        file_hash: String,
    ) -> Result<Option<uuid::Uuid>, RepoError> {
        let result = sqlx::query!(
            "SELECT ref_count FROM metadata WHERE user_id = $1 AND file_hash = $2 FOR UPDATE",
            user_id,
            file_hash
        )
        .fetch_one(&mut *exec)
        .await?;

        if result.ref_count == 1 {
            let row = sqlx::query!(
                "DELETE FROM metadata WHERE user_id = $1 AND file_hash = $2 RETURNING id",
                user_id,
                file_hash
            )
            .fetch_one(exec)
            .await?;

            Ok(Some(row.id))
        } else {
            sqlx::query!(
                "UPDATE metadata SET ref_count = ref_count - 1 WHERE user_id = $1 AND file_hash = $2",
                user_id,
                file_hash
            )
            .execute(exec)
            .await?;
            Ok(None)
        }
    }
}
