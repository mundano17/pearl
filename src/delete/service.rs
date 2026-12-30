use thiserror::Error;
use tokio::sync::mpsc;

use crate::{
    delete::repo::{PostgresDeleteRepo, RepoError},
    tx_manager::{self, TxError, TxManager},
};

pub struct DeleteService {
    pub repo: PostgresDeleteRepo,
    pub txmanager: TxManager,
    pub sender: mpsc::UnboundedSender<String>,
}

pub fn new_delete_service(
    pool: sqlx::PgPool,
    sender: mpsc::UnboundedSender<String>,
) -> DeleteService {
    DeleteService {
        repo: PostgresDeleteRepo {},
        txmanager: tx_manager::new(pool),
        sender,
    }
}

#[derive(Debug, Error)]
pub enum DeleteError {
    #[error("Repository error: {0}")]
    Repository(#[from] RepoError),
    #[error("invalid input")]
    UUIDError(#[from] uuid::Error),
    #[error("send error")]
    SendError(#[from] mpsc::error::SendError<String>),
}

impl From<TxError<DeleteError>> for DeleteError {
    fn from(err: TxError<DeleteError>) -> Self {
        match err {
            TxError::Database(e) => DeleteError::Repository(RepoError::InternalRepoError(e)),
            TxError::Operation(e) => e,
        }
    }
}

impl DeleteService {
    pub async fn delete_file(&self, user_id: &str, file_id: i32) -> Result<(), DeleteError> {
        let id = self
            .txmanager
            .run(async |tx| -> Result<Option<uuid::Uuid>, DeleteError> {
                let hash = self
                    .repo
                    .delete_file(tx, uuid::Uuid::parse_str(user_id)?, file_id)
                    .await?;
                let id = self
                    .repo
                    .delete_metadata(tx, uuid::Uuid::parse_str(user_id)?, hash)
                    .await?;
                Ok(id)
            })
            .await?;

        if let Some(id) = id {
            self.sender.send(id.to_string())?;
        }

        Ok(())
    }
}
