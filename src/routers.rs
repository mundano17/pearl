use std::sync::Arc;

use axum::{Router, routing::post};
use sqlx::{Pool, Sqlite, sqlite::SqlitePoolOptions};

use crate::{
    AppState,
    authorization::{
        handlers::{login, register, rotate_tokens},
        service::new_auth_service,
    },
};

pub fn get_auth_router() -> Router<AppState> {
    Router::new()
        .route("/users/login", post(login))
        .route("/users/register", post(register))
        .route("/users/rotate", post(rotate_tokens))
}

pub async fn get_router(pool: Pool<Sqlite>) -> Router {
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    let auth_service = new_auth_service(pool);
    let state = AppState {
        auth: Arc::new(auth_service),
    };

    get_auth_router().with_state(state)
}

pub async fn get_test_router() -> Router {
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    get_router(pool).await
}
