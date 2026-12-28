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
        query!(
            "UPDATE UPLOAD SET status = $1 WHERE user_id = $2 AND upload_id = $3",
            UploadStatus::Cancelled.as_str(),
            user_id,
            upload_id
        )
        .execute(&self.pool)
        .await?;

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

    pub async fn get_file_size(&self, upload_id: uuid::Uuid) -> Result<i64, RepoError> {
        let rec = sqlx::query!(
            "SELECT filesize FROM upload WHERE upload_id = $1",
            &upload_id
        )
        .fetch_one(&self.pool)
        .await?;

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

    pub async fn get_upload_status(&self, upload_id: uuid::Uuid) -> Result<String, RepoError> {
        let rec = sqlx::query!("SELECT status FROM upload WHERE upload_id = $1", &upload_id)
            .fetch_one(&self.pool)
            .await?;

        Ok(rec.status)
    }

    pub async fn set_upload_status_to_finish(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3",
            UploadStatus::Finishing.as_str(),
            &upload_id,
            &user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn set_upload_status_to_completed(
        &self,
        upload_id: uuid::Uuid,
        user_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE upload SET status = $1 WHERE upload_id = $2 AND user_id = $3",
            UploadStatus::Completed.as_str(),
            &upload_id,
            &user_id
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn upsert_metadata(
        &self,
        exec: &mut sqlx::PgConnection,
        user_id: uuid::Uuid,
        filehash: &str,
        salt: &[u8],
    ) -> Result<(i32, uuid::Uuid), RepoError> {
        let rec = sqlx::query!(
        "INSERT INTO metadata (user_id, file_hash, ref_count, salt) VALUES ($1, $2, 1, $3) ON CONFLICT (user_id, file_hash) DO UPDATE SET ref_count = metadata.ref_count + 1 RETURNING metadata.ref_count,metadata.id",
            &user_id,
            filehash,
            salt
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
