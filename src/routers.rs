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
    delete::{handlers::delete_file, service::new_delete_service},
    download::{handlers::download_file, service::new_download_service},
    search::{handlers::search_file, service::new_search_service},
    upload::{
        handlers::{add_chunk, cancel_upload, finish_upload, init_upload},
        service::new_upload_service,
    },
    utils::Storage,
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

pub fn get_download_router() -> Router<AppState> {
    Router::new()
        .route("/download/{file_id}", post(download_file))
        .layer(middleware::from_fn(auth_middleware))
}

pub fn get_delete_router() -> Router<AppState> {
    Router::new()
        .route("/delete/{file_id}", post(delete_file))
        .layer(middleware::from_fn(auth_middleware))
}

pub fn get_search_router() -> Router<AppState> {
    Router::new()
        .route("/search/", post(search_file))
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
        pool.clone(),
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
    );

    let lock = Arc::new(dashmap::DashMap::new());
    let download_service = new_download_service(
        pool.clone(),
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
        lock,
    );

    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel::<String>();
    let delete_bg_service = crate::delete::bg_service::BgDeleteService::new(
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
        Arc::clone(&download_service.lock),
    );
    tokio::spawn(async move {
        delete_bg_service.bg_delete_blob_job(receiver).await;
    });
    let delete_service = new_delete_service(pool.clone(), sender.clone());
    let search_service = new_search_service(pool.clone());

    let state = AppState {
        auth: Arc::new(auth_service),
        upload: Arc::new(upload_service),
        download: Arc::new(download_service),
        delete: Arc::new(delete_service),
        search: Arc::new(search_service),
    };

    let auth = get_auth_router();
    let upload = get_upload_router();
    let download = get_download_router();
    let delete = get_delete_router();
    let search = get_search_router();
    Router::new()
        .merge(auth)
        .merge(upload)
        .merge(download)
        .merge(delete)
        .merge(search)
        .with_state(state)
}

#[cfg(test)]
pub async fn test_router(pool: Pool<Postgres>) -> Router {
    use crate::search::service::new_search_service;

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
        pool.clone(),
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
    );

    let lock = Arc::new(dashmap::DashMap::new());
    let download_service = new_download_service(
        pool.clone(),
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
        lock,
    );

    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel::<String>();
    let delete_bg_service = crate::delete::bg_service::BgDeleteService::new(
        Storage {
            tmp_dir: tmp_dir.clone(),
            finish_dir: finish_dir.clone(),
        },
        Arc::clone(&download_service.lock),
    );
    tokio::spawn(async move {
        delete_bg_service.bg_delete_blob_job(receiver).await;
    });
    let delete_service = new_delete_service(pool.clone(), sender.clone());

    let search_service = new_search_service(pool.clone());

    let state = AppState {
        auth: Arc::new(auth_service),
        upload: Arc::new(upload_service),
        download: Arc::new(download_service),
        delete: Arc::new(delete_service),
        search: Arc::new(search_service),
    };

    let auth = get_auth_router();
    let upload = get_upload_router();
    let download = get_download_router();
    let delete = get_delete_router();
    let search = get_search_router();

    Router::new()
        .merge(auth)
        .merge(upload)
        .merge(download)
        .merge(delete)
        .merge(search)
        .with_state(state)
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
