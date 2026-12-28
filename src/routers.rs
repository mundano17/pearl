use std::{env, path::PathBuf, sync::Arc};

use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};

use sqlx::{Pool, Postgres};

use crate::{
    AppState,
    authorization::{
        handlers::{login, register, rotate_tokens},
        jwt,
        service::new_auth_service,
    },
    upload::{
        handlers::{add_chunk, cancel_upload, finish_upload, init_upload},
        service::{UploadStorage, new_upload_service},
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
        .route("/upload/{upload_id}/add", post(add_chunk))
        .route("/upload/{upload_id}/finish", post(finish_upload))
        .layer(middleware::from_fn(auth_middleware))
}

pub async fn get_router(pool: Pool<Postgres>) -> Router {
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    let auth_service = new_auth_service(pool.clone());
    let base_dir = PathBuf::from(env::var("STORAGE_DIR").unwrap_or_else(|_| String::from("data")));
    let tmp_dir = base_dir.join("tmp");
    let finish_dir = base_dir.join("finished");
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .expect("Failed to create tmp dir");
    tokio::fs::create_dir_all(&finish_dir)
        .await
        .expect("Failed to create finish dir");
    let upload_service = new_upload_service(
        pool,
        UploadStorage {
            tmp_dir,
            finish_dir,
        },
    );
    let state = AppState {
        auth: Arc::new(auth_service),
        upload: Arc::new(upload_service),
    };

    let auth = get_auth_router();
    let upload = get_upload_router();
    Router::new().merge(auth).merge(upload).with_state(state)
}

#[cfg(test)]
pub async fn test_router(pool: Pool<Postgres>) -> Router {
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");
    let auth_service = new_auth_service(pool.clone());
    let tmp_dir = PathBuf::from("test-data/tmp");
    let finish_dir = PathBuf::from("test-data/finished");
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .expect("Failed to create test tmp dir");
    tokio::fs::create_dir_all(&finish_dir)
        .await
        .expect("Failed to create test finish dir");
    let upload_service = new_upload_service(
        pool,
        UploadStorage {
            tmp_dir,
            finish_dir,
        },
    );
    let state = AppState {
        auth: Arc::new(auth_service),
        upload: Arc::new(upload_service),
    };

    let auth = get_auth_router();
    let upload = get_upload_router();
    Router::new().merge(auth).merge(upload).with_state(state)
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
