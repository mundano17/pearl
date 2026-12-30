use std::{path::PathBuf, sync::Arc};

use bytes::Bytes;
use dashmap::DashMap;
use futures::{Stream, stream};
use thiserror::Error;
use tokio::sync::{OwnedRwLockReadGuard, RwLock};

use crate::{
    download::repo::{PostgresDownloadRepo, RepoError, new_postgres_download_repo},
    tx_manager::{self, TxManager},
    utils::{Storage, UtilsError, decrypt},
};

pub struct DownloadService {
    pub repo: PostgresDownloadRepo,
    pub txmanager: TxManager,
    pub storage: Storage,
    pub lock: Arc<DashMap<String, Arc<RwLock<()>>>>,
}

pub fn new_download_service(
    pool: sqlx::PgPool,
    storage: Storage,
    lock: Arc<DashMap<String, Arc<RwLock<()>>>>,
) -> DownloadService {
    DownloadService {
        repo: new_postgres_download_repo(pool.clone()),
        txmanager: tx_manager::new(pool),
        storage,
        lock,
    }
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
    #[error("invalid chunk length")]
    InvalidChunkLength,
    #[error("chacha20 error")]
    ChaCha20Error,
    #[error(transparent)]
    IOError(#[from] std::io::Error),
}

pub struct ChunkState {
    chunk_count: i64,
    chunk_index: i64,
    dir: PathBuf,
    key: [u8; 32],
    _read_guard: OwnedRwLockReadGuard<()>,
}

// download steps
impl DownloadService {
    pub async fn download_file(
        &self,
        user_id: &str,
        file_id: i32,
    ) -> Result<
        (
            impl Stream<Item = Result<Bytes, DownloadError>> + Send + 'static,
            String,
            i64,
        ),
        DownloadError,
    > {
        let (id, filename, filesize) = self
            .repo
            .get_file_metadata(uuid::Uuid::parse_str(user_id).unwrap(), file_id)
            .await?;

        let metadata_id = id.to_string();

        let guard = self
            .lock
            .entry(metadata_id.clone())
            .or_insert_with(|| Arc::new(RwLock::new(())))
            .clone();

        let _read_guard = guard.read_owned().await;

        let (chunk_count, salt) = self.repo.get_chunk_count(id).await?;

        let state = ChunkState {
            chunk_count,
            chunk_index: 0,
            dir: self.storage.finish_dir.clone().join(metadata_id),
            key: crate::utils::get_derived_key(&salt).await,
            _read_guard,
        };

        let x = stream::unfold(state, |mut state| async move {
            if state.chunk_index >= state.chunk_count {
                return None;
            }

            let path = state.dir.join(state.chunk_index.to_string());

            let result: Result<Bytes, DownloadError> = async {
                let encrypted_chunk = tokio::fs::read(&path).await?;
                let plaintext =
                    decrypt(&state.key, &encrypted_chunk)
                        .await
                        .map_err(|e| match e {
                            UtilsError::InvalidChunkLength => DownloadError::InvalidChunkLength,
                            UtilsError::ChaCha20Error => DownloadError::ChaCha20Error,
                        })?;
                Ok(Bytes::from(plaintext))
            }
            .await;

            if result.is_err() {
                state.chunk_index = state.chunk_count;
            }

            state.chunk_index += 1;
            Some((result, state))
        });

        Ok((x, filename, filesize))
    }
}
