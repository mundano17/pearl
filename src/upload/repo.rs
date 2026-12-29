use crate::upload::service::UploadStatus;
use sqlx::{PgPool, query};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RepoError {
    #[error("Upload Repo Error: {0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record not found")]
    RecordNotFound,
}

pub struct PostgresUploadRepo {
    pool: PgPool,
}

pub fn new_postgres_upload_repo(pool: PgPool) -> PostgresUploadRepo {
    PostgresUploadRepo { pool }
}

#[derive(PartialEq)]
pub enum ChunkInsertion {
    AlreadyExists,
    Conflict,
    Inserted,
}

#[derive(Debug, PartialEq)]
pub enum FinishClaim {
    Acquired,
    AlreadyCompleted,
    NotActive(String),
}

impl PostgresUploadRepo {
    pub async fn insert_new_upload_record(
        &self,
        user_id: uuid::Uuid,
        filesize: &i64,
        filehash: &str,
        filename: &str,
        salt: &[u8],
        upload_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        query!(
            "INSERT INTO UPLOAD(user_id, filesize, filehash, filename,salt,upload_id ) VALUES ($1,$2,$3,$4,$5,$6)",
            user_id,
            filesize,
            filehash,
            filename,
            salt,
            upload_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn cancel_upload_record(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        let res = query!(
            "UPDATE UPLOAD SET status = $1 WHERE user_id = $2 AND upload_id = $3 AND status = $4",
            UploadStatus::Cancelled.as_str(),
            user_id,
            upload_id,
            UploadStatus::Active.as_str()
        )
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(RepoError::RecordNotFound);
        }
        Ok(())
    }

    pub async fn insert_new_chunk(
        &self,
        exec: &mut sqlx::PgConnection,
        upload_id: uuid::Uuid,
        chunk_id: &i32,
        chunk_hash: &str,
    ) -> Result<ChunkInsertion, RepoError> {
        let res = sqlx::query!(
            "INSERT INTO UPLOAD_CHUNK_TABLE(upload_id,chunk_id,chunk_hash) VALUES ($1,$2,$3) ON CONFLICT(upload_id,chunk_id) DO NOTHING RETURNING chunk_hash",
            upload_id,
            chunk_id,
            chunk_hash
        )
        .fetch_optional(&mut *exec)
        .await?;

        match res {
            Some(_) => Ok(ChunkInsertion::Inserted),
            None => {
                let selection_res = sqlx::query!(
            "SELECT chunk_hash FROM UPLOAD_CHUNK_TABLE WHERE chunk_id = $1 AND upload_id = $2",
            chunk_id,
            upload_id
        )
        .fetch_one(&mut *exec)
        .await?;
                if selection_res.chunk_hash != chunk_hash {
                    Ok(ChunkInsertion::Conflict)
                } else {
                    Ok(ChunkInsertion::AlreadyExists)
                }
            }
        }
    }

    pub async fn get_salt(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<Vec<u8>, RepoError> {
        let res = sqlx::query!(
            "SELECT salt FROM upload WHERE upload_id = $1 AND user_id = $2",
            upload_id,
            user_id,
        )
        .fetch_one(&self.pool)
        .await;

        match res {
            Ok(rec) => Ok(rec.salt),
            Err(err) => match err {
                sqlx::Error::RowNotFound => Err(RepoError::RecordNotFound),
                _ => Err(RepoError::InternalRepoError(err)),
            },
        }
    }

    pub async fn get_file_size(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<i64, RepoError> {
        let rec = sqlx::query!(
            "SELECT filesize FROM upload WHERE upload_id = $1 AND user_id = $2",
            &upload_id,
            &user_id
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|err| match err {
            sqlx::Error::RowNotFound => RepoError::RecordNotFound,
            _ => RepoError::InternalRepoError(err),
        })?;

        Ok(rec.filesize)
    }

    pub async fn get_file_hash_name(
        &self,
        upload_id: uuid::Uuid,
    ) -> Result<(String, String), RepoError> {
        let rec = sqlx::query!(
            "SELECT filehash, filename FROM upload WHERE upload_id = $1",
            &upload_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok((rec.filehash, rec.filename))
    }

    pub async fn get_chunk_count(&self, upload_id: uuid::Uuid) -> Result<i64, RepoError> {
        let rec = sqlx::query!(
            "SELECT COUNT(*) FROM upload_chunk_table WHERE upload_id = $1",
            &upload_id,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok((rec.count.unwrap_or(0)) as i64)
    }

    pub async fn get_upload_status(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
        exec: &mut sqlx::PgConnection,
    ) -> Result<String, RepoError> {
        let rec = sqlx::query!(
            "SELECT status FROM upload WHERE upload_id = $1 AND user_id = $2 FOR UPDATE",
            &upload_id,
            &user_id
        )
        .fetch_one(&mut *exec)
        .await?;

        Ok(rec.status)
    }

    pub async fn get_salt_and_status(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(Vec<u8>, String), RepoError> {
        let rec = sqlx::query!(
            "SELECT salt, status FROM upload WHERE upload_id = $1 AND user_id = $2",
            &upload_id,
            &user_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok((rec.salt, rec.status))
    }

    pub async fn get_upload_info_and_set_status_to_finishing(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
        executor: &mut sqlx::PgConnection,
    ) -> Result<Option<(String, String, i64, String, Vec<u8>)>, RepoError> {
        let rec = sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3 AND status = $4 RETURNING filehash, filename, filesize, status, salt",
            UploadStatus::Finishing.as_str(),
            &upload_id,
            &user_id,
            UploadStatus::Active.as_str()
        )
            .fetch_optional(&mut *executor)
        .await?;

        Ok(rec.map(|r| (r.filehash, r.filename, r.filesize, r.status, r.salt)))
    }

    pub async fn get_upload_info(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(String, String, i64, Vec<u8>), RepoError> {
        let rec = sqlx::query!(
            "SELECT filehash, filename, filesize, salt FROM upload WHERE upload_id = $1 AND user_id = $2",
            &upload_id,
            &user_id
        )
        .fetch_one(&self.pool)
        .await?;

        Ok((rec.filehash, rec.filename, rec.filesize, rec.salt))
    }

    pub async fn set_upload_status_to_active(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3 AND status = $4",
            UploadStatus::Active.as_str(),
            &upload_id,
            &user_id,
            UploadStatus::Finishing.as_str()
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn set_upload_status_to_finishing(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
        exec: &mut sqlx::PgConnection,
    ) -> Result<FinishClaim, RepoError> {
        let res = sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3 AND status = $4 RETURNING status",
            UploadStatus::Finishing.as_str(),
            &upload_id,
            &user_id,
            UploadStatus::Active.as_str()
        )
        .fetch_optional(&mut *exec)
        .await?;

        match res {
            Some(_) => Ok(FinishClaim::Acquired),
            None => {
                let rec = sqlx::query!(
                    "SELECT status FROM upload WHERE upload_id = $1 AND user_id = $2",
                    &upload_id,
                    &user_id
                )
                .fetch_optional(&mut *exec)
                .await?
                .ok_or(RepoError::RecordNotFound)?;

                if rec.status == UploadStatus::Completed.as_str() {
                    Ok(FinishClaim::AlreadyCompleted)
                } else {
                    Ok(FinishClaim::NotActive(rec.status))
                }
            }
        }
    }

    pub async fn set_upload_status_to_completed(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
        exec: &mut sqlx::PgConnection,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3 AND status = $4",
            UploadStatus::Completed.as_str(),
            &upload_id,
            &user_id,
            UploadStatus::Finishing.as_str()
        )
        .execute(&mut *exec)
        .await?;

        Ok(())
    }

    pub async fn upsert_metadata(
        &self,
        exec: &mut sqlx::PgConnection,
        user_id: uuid::Uuid,
        filehash: &str,
        salt: &[u8],
        chunk_count: i64,
    ) -> Result<(i32, uuid::Uuid), RepoError> {
        let rec = sqlx::query!(
        "INSERT INTO metadata (user_id, file_hash, ref_count, salt, chunk_count) VALUES ($1, $2, 1, $3, $4) ON CONFLICT (user_id, file_hash) DO UPDATE SET ref_count = metadata.ref_count + 1 RETURNING metadata.ref_count,metadata.id",
            &user_id,
            filehash,
            salt,
            chunk_count
        ).fetch_one(&mut *exec).await?;

        Ok((rec.ref_count, rec.id))
    }

    pub async fn insert_file_record(
        &self,
        user_id: uuid::Uuid,
        filehash: &str,
        filename: &str,
        filesize: i64,
        exec: &mut sqlx::PgConnection,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO files (user_id, file_hash, file_name, file_size) VALUES ($1, $2, $3, $4)",
            &user_id,
            filehash,
            filename,
            filesize
        )
        .execute(&mut *exec)
        .await?;

        Ok(())
    }
}
