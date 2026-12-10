use std::sync::Arc;

use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use sqlx::{Pool, Sqlite, sqlite::SqlitePoolOptions};

use crate::{
    AppState,
    authorization::{
        handlers::{login, register, rotate_tokens},
        jwt,
        service::new_auth_service,
    },
    upload::{
        handlers::{cancel_upload, init_upload},
        service::new_upload_service,
    },
};

pub fn get_auth_router() -> Router<AppState> {
    Router::new()
        .route("/users/login", post(login))
        .route("/users/register", post(register))
        .route("/users/rotate", post(rotate_tokens))
}

pub fn get_upload_router() -> Router<AppState> {
    Router::new()
        .route("/upload/start", post(init_upload))
        .route("/upload/{upload_id}/cancel", post(cancel_upload))
        .layer(middleware::from_fn(auth_middleware))
}

pub async fn get_router(pool: Pool<Sqlite>) -> Router {
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    let auth_service = new_auth_service(pool.clone());
    let upload_service = new_upload_service(pool);
    let state = AppState {
        auth: Arc::new(auth_service),
        upload: Arc::new(upload_service),
    };

    let auth = get_auth_router();
    let upload = get_upload_router();
    Router::new().merge(auth).merge(upload).with_state(state)
}

pub async fn get_test_router() -> Router {
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    get_router(pool).await
}

#[derive(Clone, Debug)]
pub struct AuthenticatedUser {
    pub user_id: String,
}

async fn auth_middleware(mut req: Request, next: Next) -> Response {
    let Some(token) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };

    let token = token.strip_prefix("Bearer ").unwrap_or(token);

    let res = jwt::decode_jwt(token, jwt::TokenType::AccessToken);
    if res.is_err() {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    req.extensions_mut().insert(AuthenticatedUser {
        user_id: res.unwrap(),
    });
    next.run(req).await
}
