use crate::{tx_manager, upload};
use crate::{
    tx_manager::TxError::{self},
    upload::repo::{
        ChunkInsertion, FinishClaim, PostgresUploadRepo, RepoError, new_postgres_upload_repo,
    },
};
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, Generate},
};
use core::fmt::{self};
use hkdf::Hkdf;
use hmac::KeyInit;
use password_hash::SaltString;
use rand_core::OsRng;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::path::Path;
use std::path::PathBuf;
use thiserror::Error;
use tokio::fs::rename;
use uuid::Uuid;

const MAX_CHUNK_SIZE: u64 = 500 * 1024;
const NONCE_LEN: usize = 12;

pub struct UploadStorage {
    pub tmp_dir: PathBuf,
    pub finish_dir: PathBuf,
}

#[derive(Debug)]
pub enum UploadStatus {
    Active,
    Cancelled,
    Finishing,
    Completed,
}

pub struct UploadService {
    pub repo: PostgresUploadRepo,
    pub txmanager: tx_manager::TxManager,
    pub storage: UploadStorage,
}

pub fn new_upload_service(pool: PgPool, storage: UploadStorage) -> UploadService {
    UploadService {
        repo: new_postgres_upload_repo(pool.clone()),
        txmanager: tx_manager::new(pool),
        storage,
    }
}

#[derive(Debug, Error)]
pub enum UploadError {
    // 500
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
    #[error("chacha20 encryption error")]
    ChaCha20Error,
    #[error("file insertion error {0}")]
    FileInsertionError(#[from] std::io::Error),

    // 400
    #[error("Chunk Hash does not match")]
    InvalidChunkHash,
    #[error("invalid input")]
    UUIDError(#[from] uuid::Error),
    #[error("Invalid chunk")]
    DifferentChunkExists,
    #[error(transparent)]
    InvalidChunkRequest(#[from] ValidateChunkError),
    #[error("status : {0}")]
    InactiveStatus(String),
    #[error("invlaid chunk count")]
    InvalidChunkCount,
    #[error("invlaid file hash")]
    InvalidFileHash,
    #[error("invalid chunk length")]
    InvalidChunkLength,
    #[error("zero file size")]
    ZeroFileSize,

    // 404
    #[error("not found")]
    RecNotFound,
}

impl UploadStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Finishing => "FINISHING",
            Self::Completed => "COMPLETED",
            Self::Cancelled => "CANCELLED",
        }
    }
}

impl fmt::Display for UploadStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Error)]
pub enum ValidateChunkError {
    #[error("Invalid offset")]
    InvalidOffset,
    #[error("Invalid Chunk Size")]
    InvalidChunkSize,
}

impl From<TxError<UploadError>> for UploadError {
    fn from(err: TxError<UploadError>) -> Self {
        match err {
            TxError::Database(e) => UploadError::Repository(RepoError::InternalRepoError(e)),
            TxError::Operation(e) => e,
        }
    }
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
        let salt = SaltString::generate(&mut OsRng);

        if *filesize <= 0_i64 {
            return Err(UploadError::ZeroFileSize);
        }
        self.repo
            .insert_new_upload_record(
                uuid::Uuid::parse_str(user_id)?,
                filesize,
                filehash,
                filename,
                salt.as_str().as_bytes(),
                upload_id.parse::<uuid::Uuid>()?,
            )
            .await?;
        Ok(upload_id)
    }

    pub async fn cancel_upload(&self, user_id: &str, upload_id: &str) -> Result<(), UploadError> {
        self.repo
            .cancel_upload_record(
                uuid::Uuid::parse_str(upload_id)?,
                uuid::Uuid::parse_str(user_id)?,
            )
            .await?;
        Ok(())
    }

    async fn get_derived_key(&self, salt: &[u8]) -> [u8; 32] {
        let ikm = std::env::var("INITIAL_MASTER_KEY")
            .expect("add the master key in the env")
            .into_bytes();
        let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let mut okm = [0u8; 32];
        hk.expand(b"chunk_data", &mut okm)
            .expect("32 is a valid length for Sha256 to output");
        okm
    }

    async fn encrypt_chunk(
        &self,
        chunk_data: &[u8],
        target_chunk_hash: &str,
        salt: &[u8],
    ) -> Result<Vec<u8>, UploadError> {
        let chunk_hash = hex::encode(Sha256::digest(chunk_data));
        if target_chunk_hash != chunk_hash {
            return Err(UploadError::InvalidChunkHash);
        }

        let okm = self.get_derived_key(salt).await;
        let nonce = Nonce::generate();
        let cipher = ChaCha20Poly1305::new((&okm).into());

        let mut buffer = Vec::with_capacity(nonce.len() + chunk_data.len() + 16);
        buffer.extend_from_slice(&nonce);
        let ciphertext_tag = cipher
            .encrypt(&nonce, chunk_data.as_ref())
            .map_err(|_| UploadError::ChaCha20Error)?;
        buffer.extend_from_slice(&ciphertext_tag);
        Ok(buffer)
    }

    pub async fn write_chunk_into_temp(
        &self,
        upload_id: &str,
        chunk: &[u8],
        chunk_id: &i32,
    ) -> Result<(), UploadError> {
        let dest_dir = self
            .storage
            .tmp_dir
            .join(upload_id)
            .join(chunk_id.to_string());
        tokio::fs::create_dir_all(dest_dir.parent().unwrap()).await?;
        tokio::fs::write(&dest_dir, chunk).await?;
        Ok(())
    }

    pub async fn validate_chunk(
        &self,
        chunk_size: u64,
        offset: u64,
        upload_id: &str,
        user_id: &str,
    ) -> Result<u64, UploadError> {
        let up_id = uuid::Uuid::parse_str(upload_id)?;
        let u_id = uuid::Uuid::parse_str(user_id)?;
        let size = self
            .repo
            .get_file_size(up_id, u_id)
            .await
            .map_err(|e| match e {
                RepoError::RecordNotFound => UploadError::RecNotFound,
                RepoError::InternalRepoError(e) => {
                    UploadError::Repository(RepoError::InternalRepoError(e))
                }
            })? as u64;

        let rem = offset % MAX_CHUNK_SIZE;
        if rem != 0_u64 || offset > size {
            return Err(ValidateChunkError::InvalidOffset.into());
        }

        if chunk_size > MAX_CHUNK_SIZE || chunk_size > size - offset || chunk_size == 0 {
            return Err(ValidateChunkError::InvalidChunkSize.into());
        }

        Ok(offset / MAX_CHUNK_SIZE)
    }

    pub async fn insert_chunk(
        &self,
        upload_id: &str,
        user_id: &str,
        chunk_data: &[u8],
        chunk_hash: &str,
        chunk_id: i32,
    ) -> Result<(), UploadError> {
        let up_id = uuid::Uuid::parse_str(upload_id)?;
        let u_id = uuid::Uuid::parse_str(user_id)?;

        let salt = self.repo.get_salt(up_id, u_id).await.map_err(|e| match e {
            RepoError::RecordNotFound => UploadError::RecNotFound,
            _ => UploadError::Repository(e),
        })?;
        let encrypted_chunk = self.encrypt_chunk(chunk_data, chunk_hash, &salt).await?;

        self.txmanager
            .run(async |tx| -> Result<(), UploadError> {
                let stat = self.repo.get_upload_status(up_id, u_id, tx).await?;
                if UploadStatus::Active.as_str() != stat {
                    return Err(UploadError::InactiveStatus(stat));
                }

                let res = self
                    .repo
                    .insert_new_chunk(tx, up_id, &chunk_id, chunk_hash)
                    .await?;

                match res {
                    ChunkInsertion::Conflict => Err(UploadError::DifferentChunkExists),
                    ChunkInsertion::AlreadyExists => Ok(()),
                    ChunkInsertion::Inserted => {
                        self.write_chunk_into_temp(upload_id, &encrypted_chunk, &chunk_id)
                            .await?;
                        Ok(())
                    }
                }
            })
            .await?;
        Ok(())
    }

    pub async fn decrypt(
        &self,
        key: &[u8; 32],
        encrypted_chunk: &[u8],
    ) -> Result<Vec<u8>, UploadError> {
        let Some((nonce_bytes, ciphertext)) = encrypted_chunk.split_first_chunk::<NONCE_LEN>()
        else {
            return Err(UploadError::InvalidChunkLength);
        };

        let cipher = ChaCha20Poly1305::new(key.into());
        let plaintext = cipher
            .decrypt(nonce_bytes.into(), ciphertext)
            .map_err(|_| UploadError::ChaCha20Error)?;

        Ok(plaintext)
    }
    pub async fn verify_file_integrity(
        &self,
        upload_id: &str,
        chunk_count: u64,
        target_hash: &str,
        salt: &[u8],
    ) -> Result<(), UploadError> {
        let key = self.get_derived_key(salt).await;
        let mut hasher = Sha256::new();
        let dir = self.storage.tmp_dir.join(upload_id);

        for chunk_id in 0..chunk_count {
            let path = dir.join(chunk_id.to_string());
            let encrypted_chunk = tokio::fs::read(&path).await?;
            let plaintext = self.decrypt(&key, &encrypted_chunk).await?;
            hasher.update(&plaintext);
        }

        let computated_hash = hex::encode(hasher.finalize());
        if computated_hash != target_hash {
            return Err(UploadError::InvalidFileHash);
        }

        Ok(())
    }

    pub async fn copy_chunks(&self, src: &Path, dest: &Path) -> Result<(), UploadError> {
        tokio::fs::create_dir_all(dest).await?;

        let mut entries = tokio::fs::read_dir(src).await?;

        while let Some(entry) = entries.next_entry().await? {
            let dest_path = dest.join(entry.file_name());
            tokio::fs::copy(entry.path(), dest_path).await?;
        }

        Ok(())
    }

    pub async fn finish_upload(&self, user_id: &str, upload_id: &str) -> Result<(), UploadError> {
        let u_id = uuid::Uuid::parse_str(user_id)?;
        let up_id = uuid::Uuid::parse_str(upload_id)?;

        let (hash, name, size, salt) = self.repo.get_upload_info(up_id, u_id).await?;

        let claim = self
            .txmanager
            .run(async |tx| -> Result<FinishClaim, UploadError> {
                Ok(self
                    .repo
                    .set_upload_status_to_finishing(up_id, u_id, tx)
                    .await?)
            })
            .await?;

        match claim {
            FinishClaim::Acquired => {}
            FinishClaim::AlreadyCompleted => return Ok(()),
            FinishClaim::NotActive(status) => return Err(UploadError::InactiveStatus(status)),
        }

        let file_integrity_res = async {
            let target_no_of_chunks = (size as u64).div_ceil(MAX_CHUNK_SIZE);
            let no_of_chunks = self.repo.get_chunk_count(up_id).await? as u64;
            if no_of_chunks != target_no_of_chunks {
                return Err(UploadError::InvalidChunkCount);
            }
            self.verify_file_integrity(upload_id, no_of_chunks, &hash, &salt)
                .await?;
            Ok(())
        }
        .await;

        if let Err(e) = file_integrity_res {
            self.repo.set_upload_status_to_active(up_id, u_id).await?;
            return Err(e);
        }

        let mut moved = false;
        let mut id = uuid::Uuid::nil();
        let tx_res = self
            .txmanager
            .run(async |tx| -> Result<(), UploadError> {
                let (ref_count, metadata_id) =
                    self.repo.upsert_metadata(tx, u_id, &hash, &salt).await?;
                if ref_count == 1 {
                    let src = self.storage.tmp_dir.join(upload_id);
                    let dest = self.storage.finish_dir.join(metadata_id.to_string());
                    rename(&src, &dest).await?;
                    moved = true;
                    id = metadata_id;
                }

                self.repo
                    .insert_file_record(u_id, &hash, &name, size, tx)
                    .await?;

                self.repo
                    .set_upload_status_to_completed(up_id, u_id, tx)
                    .await?;
                Ok(())
            })
            .await;

        if tx_res.is_err() && moved {
            let dest = self.storage.finish_dir.join(id.to_string());
            let src = self.storage.tmp_dir.join(upload_id);
            let _ = rename(&dest, &src).await;
        }

        tx_res?;

        Ok(())
    }
}
