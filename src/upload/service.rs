use crate::{tx_manager, upload};
use crate::{
    tx_manager::TxError::{self},
    upload::{
        repo::{ChunkInsertion, PostgresUploadRepo, RepoError, new_postgres_upload_repo},
        service::UploadError::SaltNotFound,
    },
};
use chacha20poly1305::{
    ChaCha20Poly1305, Nonce,
    aead::{Aead, Generate},
};
use core::fmt::{self, Display};
use hkdf::Hkdf;
use hmac::KeyInit;
use password_hash::SaltString;
use rand_core::OsRng;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::path::Path;
use std::{fs, path::PathBuf};
use thiserror::Error;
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
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
    #[error("Chunk Hash does not match")]
    InvalidChunkHash,
    #[error("chacha20 encryption error")]
    ChaCha20Error,
    #[error("invalid input")]
    UUIDError(#[from] uuid::Error),
    #[error("Invalid chunk")]
    DifferentChunkExists,
    #[error("chunk exists")]
    ChunkExists,
    #[error("file insertion error {0}")]
    FileInsertionError(#[from] std::io::Error),
    #[error("salt not found")]
    SaltNotFound,
    #[error(transparent)]
    InvalidChunkRequest(#[from] ValidateChunkError),
    #[error("status : {0}")]
    InactiveStatus(String),
    #[error("invlaid chunk count")]
    InvalidChunkCount,
    #[error("invlaid file hash")]
    InvalidFileHash,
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
    ) -> Result<u64, UploadError> {
        let size = self
            .repo
            .get_file_size(uuid::Uuid::parse_str(upload_id)?)
            .await? as u64;

        let rem = offset % MAX_CHUNK_SIZE;
        if rem != 0_u64 || offset > size {
            return Err(ValidateChunkError::InvalidOffset.into());
        }

        if chunk_size > MAX_CHUNK_SIZE || chunk_size > size - offset {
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
        let stat = self.repo.get_upload_status(up_id).await?;
        if UploadStatus::Active.as_str() != stat {
            return Err(UploadError::InactiveStatus(stat));
        }

        let salt = self
            .repo
            .get_salt(up_id, uuid::Uuid::parse_str(user_id)?)
            .await
            .map_err(|err| match err {
                RepoError::RecordNotFound => SaltNotFound,
                RepoError::InternalRepoError(_) => UploadError::Repository(err),
            })?;
        let encrypted_chunk = self.encrypt_chunk(chunk_data, chunk_hash, &salt).await?;

        self.txmanager
            .run(async |tx| -> Result<(), UploadError> {
                let res = self
                    .repo
                    .insert_new_chunk(tx, up_id, &chunk_id, chunk_hash)
                    .await?;

                match res {
                    ChunkInsertion::Conflict => Err(UploadError::DifferentChunkExists),
                    ChunkInsertion::AlreadyExists => Err(UploadError::ChunkExists),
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

    // 1. no more inserts and check upload is not cancelled
    // 2. check if all chunks are inserted
    // 3. gather all the chunks, decrypt and hash it into a hasher and continue.
    // 4. verify the full file integrity
    // 5. use an transaction manager to run an UPDATE to ref and insert file operation
    // 6. return suitable erros

    pub async fn decrypt(
        &self,
        key: &[u8; 32],
        encrypted_chunk: &[u8],
    ) -> Result<Vec<u8>, UploadError> {
        let (nonce_bytes, ciphertext) = encrypted_chunk.split_at(NONCE_LEN);
        let nonce = Nonce::try_from(nonce_bytes).map_err(|_| UploadError::ChaCha20Error)?;
        let cipher = ChaCha20Poly1305::new(key.into());
        let plaintext = cipher
            .decrypt(&nonce, ciphertext.as_ref())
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

        let stat = self.repo.get_upload_status(up_id).await?;
        if UploadStatus::Completed.as_str() == stat {
            return Ok(());
        }
        if UploadStatus::Active.as_str() != stat {
            return Err(UploadError::InactiveStatus(stat));
        }

        self.repo.set_upload_status_to_finish(up_id, u_id).await?;

        let size = self
            .repo
            .get_file_size(uuid::Uuid::parse_str(upload_id)?)
            .await? as u64;
        let target_no_of_chunks = size.div_ceil(MAX_CHUNK_SIZE);
        let no_of_chunks = self.repo.get_chunk_count(up_id).await? as u64;
        if no_of_chunks != target_no_of_chunks {
            return Err(UploadError::InvalidChunkCount);
        }

        let (hash, name) = self.repo.get_file_hash_name(up_id).await?;
        let salt = &self.repo.get_salt(up_id, u_id).await?;
        self.verify_file_integrity(upload_id, no_of_chunks, &hash, salt)
            .await?;

        self.txmanager
            .run(async |tx| -> Result<(), UploadError> {
                let (ref_count, metadata_id) =
                    self.repo.upsert_metadata(tx, u_id, &hash, salt).await?;
                if ref_count == 1 {
                    let temp_dir = self.storage.tmp_dir.join(upload_id);
                    let dest_dir = self.storage.finish_dir.join(metadata_id.to_string());
                    self.copy_chunks(&temp_dir, &dest_dir).await?;
                }

                self.repo
                    .insert_file_record(u_id, &hash, &name, size as i64, tx)
                    .await?;

                self.repo
                    .set_upload_status_to_completed(up_id, u_id)
                    .await?;
                Ok(())
            })
            .await?;

        Ok(())
    }
}
