use sqlx::{PgPool, Postgres, Transaction};
use thiserror::Error;

pub struct TxManager {
    pool: PgPool,
}

pub fn new(pool: PgPool) -> TxManager {
    TxManager { pool }
}

#[derive(Error, Debug)]
pub enum TxError<E> {
    #[error("{0}")]
    Database(sqlx::Error),
    #[error("{0}")]
    Operation(E),
}

impl TxManager {
    pub async fn run<F, T, E>(&self, func: F) -> Result<T, TxError<E>>
    where
        F: AsyncFnOnce(&mut Transaction<'_, Postgres>) -> Result<T, E>,
    {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|err| TxError::Database(err))?;
        let val = func(&mut tx).await.map_err(|err| TxError::Operation(err))?;
        tx.commit().await.map_err(|err| TxError::Database(err))?;
        Ok(val)
    }
}
