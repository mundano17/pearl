mod authorization;
mod download;
mod routers;
#[cfg(test)]
mod tests;
mod tx_manager;
mod upload;
mod utils;
use std::env;
use std::sync::Arc;

use sqlx::postgres::PgPoolOptions;

use crate::authorization::service::AuthService;
use crate::download::service::DownloadService;
use crate::upload::service::UploadService;

#[derive(Clone)]
pub struct AppState {
    pub auth: Arc<AuthService>,
    pub upload: Arc<UploadService>,
    pub download: Arc<DownloadService>,
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let api_url = env::var("API_URL").expect("API_URL must be set");
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .unwrap();

    let app = routers::get_router(pool).await;
    let listener = tokio::net::TcpListener::bind(api_url).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
