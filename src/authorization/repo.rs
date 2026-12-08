use sqlx::{error::ErrorKind, sqlite::SqlitePool};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum RepoError {
    #[error("{0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record Exists")]
    AlreadyExists,
}

pub struct SQLiteAuthRepo {
    pool: SqlitePool,
}

pub fn new_sqlite_auth_repo(pool: SqlitePool) -> SQLiteAuthRepo {
    SQLiteAuthRepo { pool: pool }
}

impl SQLiteAuthRepo {
    pub async fn create_user(&self, email: &str, hashed_password: &str) -> Result<(), RepoError> {
        match sqlx::query!(
            "INSERT INTO USERS(email, hashed_password, user_id) VALUES (?,?,?)",
            email,
            hashed_password,
            Uuid::new_v4().to_string(),
        )
        .execute(&self.pool)
        .await
        {
            Ok(_) => Ok(()),
            Err(sqlx::Error::Database(err)) => match err.kind() {
                ErrorKind::UniqueViolation => Err(RepoError::AlreadyExists),
                _ => Err(RepoError::InternalRepoError(sqlx::Error::Database(err))),
            },
            Err(e) => Err(RepoError::InternalRepoError(e)),
        }
    }

    pub async fn get_hashed_password(&self, email: &str) -> Result<Option<String>, RepoError> {
        let res = sqlx::query!("SELECT hashed_password FROM USERS WHERE email = ?", email,)
            .fetch_optional(&self.pool)
            .await?;

        Ok(res.map(|row| row.hashed_password))
    }

    pub async fn add_refresh_token(
        &self,
        hashed_refresh_token: &str,
        user_id: &str,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE USERS SET hashed_refresh_token = ? WHERE user_id = ?",
            hashed_refresh_token,
            user_id,
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn get_user_id(
        &self,
        email: &str,
        hashed_password: &str,
    ) -> Result<String, RepoError> {
        let row = sqlx::query!(
            "SELECT user_id FROM USERS WHERE email = ? AND hashed_password = ?",
            email,
            hashed_password,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row.user_id)
    }

    pub async fn get_refresh_token(&self, user_id: &str) -> Result<Option<String>, RepoError> {
        let row = sqlx::query!(
            "SELECT hashed_refresh_token FROM USERS WHERE user_id = ?",
            user_id,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.hashed_refresh_token)
    }

    pub async fn rotate_refresh_token(
        &self,
        user_id: &str,
        prev_hashed_refresh_token: &str,
        new_hashed_refresh_token: &str,
    ) -> Result<u64, RepoError> {
        let res = sqlx::query!("UPDATE USERS SET hashed_refresh_token = ? WHERE user_id = ? AND hashed_refresh_token = ?",
    new_hashed_refresh_token,
    user_id,
    prev_hashed_refresh_token
)
            .execute(&self.pool)
            .await?;

        Ok(res.rows_affected())
    }
}
