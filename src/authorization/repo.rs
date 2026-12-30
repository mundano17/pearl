use sqlx::error::ErrorKind;
use sqlx::postgres::PgPool;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RepoError {
    #[error("{0}")]
    InternalRepoError(#[from] sqlx::Error),
    #[error("Record Exists")]
    AlreadyExists,
}

pub struct PostgresAuthRepo {
    pool: PgPool,
}

pub fn new_postgres_auth_repo(pool: PgPool) -> PostgresAuthRepo {
    PostgresAuthRepo { pool }
}

impl PostgresAuthRepo {
    pub async fn create_user(&self, email: &str, hashed_password: &str) -> Result<(), RepoError> {
        match sqlx::query!(
            "INSERT INTO USERS(email, hashed_password) VALUES ($1,$2)",
            email,
            hashed_password,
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
        let res = sqlx::query!("SELECT hashed_password FROM USERS WHERE email = $1", email,)
            .fetch_optional(&self.pool)
            .await?;

        Ok(res.map(|row| row.hashed_password))
    }

    pub async fn add_refresh_token(
        &self,
        hashed_refresh_token: &str,
        user_id: uuid::Uuid,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE USERS SET hashed_refresh_token = $1 WHERE user_id = $2",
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
            "SELECT user_id FROM USERS WHERE email = $1 AND hashed_password = $2",
            email,
            hashed_password,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(row.user_id.to_string())
    }

    pub async fn get_refresh_token(
        &self,
        user_id: uuid::Uuid,
    ) -> Result<Option<String>, RepoError> {
        let row = sqlx::query!(
            "SELECT hashed_refresh_token FROM USERS WHERE user_id = $1",
            user_id,
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row.hashed_refresh_token)
    }

    pub async fn rotate_refresh_token(
        &self,
        user_id: uuid::Uuid,
        prev_hashed_refresh_token: &str,
        new_hashed_refresh_token: &str,
    ) -> Result<u64, RepoError> {
        let res = sqlx::query!("UPDATE USERS SET hashed_refresh_token = $1 WHERE user_id = $2 AND hashed_refresh_token = $3",
    new_hashed_refresh_token,
    user_id,
    prev_hashed_refresh_token
)
            .execute(&self.pool)
            .await?;

        Ok(res.rows_affected())
    }
}
