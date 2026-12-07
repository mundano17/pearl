mod authorization;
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

pub fn get_router() -> Router<AppState> {
    Router::new()
        .route("/users/login", post(login))
        .route("/users/register", post(register))
        .route("/users/rotate", post(rotate_tokens))
}

#[tokio::main]
async fn main() {
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite://pearl.db")
        .await
        .unwrap();

    let auth_service = new_auth_service(pool);
    let state = AppState {
        auth: Arc::new(auth_service),
    };

    let app = get_router().with_state(state);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
