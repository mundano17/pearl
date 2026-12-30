mod authorization;
mod delete;
mod download;
mod routers;
mod search;
#[cfg(test)]
mod tests;
mod tx_manager;
mod upload;
mod utils;
use crate::authorization::service::AuthService;
use crate::delete::service::DeleteService;
use crate::download::service::DownloadService;
use crate::search::service::SearchService;
use crate::upload::service::UploadService;
use sqlx::postgres::PgPoolOptions;
use std::env;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub auth: Arc<AuthService>,
    pub upload: Arc<UploadService>,
    pub download: Arc<DownloadService>,
    pub delete: Arc<DeleteService>,
    pub search: Arc<SearchService>,
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let api_url = env::var("API_URL").expect("API_URL must be set");
    println!("Starting server at {}", api_url);
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .unwrap();

    let app = routers::get_router(pool).await;
    let listener = tokio::net::TcpListener::bind(api_url).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
