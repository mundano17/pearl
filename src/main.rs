mod authorization;
mod tests;
use std::env;
use std::sync::Arc;

use crate::authorization::handlers::{register, rotate_tokens};
use crate::authorization::service::new_auth_service;
use crate::authorization::{handlers::login, service::AuthService};

use axum::Router;
use axum::routing::post;
use sqlx::sqlite::SqlitePoolOptions;

#[derive(Clone)]
pub struct AppState {
    pub auth: Arc<AuthService>,
}

pub fn get_auth_router() -> Router<AppState> {
    Router::new()
        .route("/users/login", post(login))
        .route("/users/register", post(register))
        .route("/users/rotate", post(rotate_tokens))
}

pub async fn get_router() -> Router {
    dotenvy::dotenv().ok();
    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .unwrap();

    let auth_service = new_auth_service(pool);
    let state = AppState {
        auth: Arc::new(auth_service),
    };

    get_auth_router().with_state(state)
}

pub async fn get_test_router() -> Router {
    dotenvy::dotenv().ok();
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite::memory:")
        .await
        .unwrap();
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

#[tokio::main]
async fn main() {
    let app = get_router().await;
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
