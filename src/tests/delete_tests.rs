use std::path::PathBuf;

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{StatusCode, header},
};
use rand::Rng;
use rand::rngs::StdRng;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;

use crate::{
    routers::test_router,
    tests::shared_utils::{auth_setup, send_delete, send_download, upload_bytes},
};

#[sqlx::test]
async fn delete_unique_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let payload = b"hello world";
    let filename = "hello.txt";
    let file_id = upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;

    let metadata_id = sqlx::query!(
        "SELECT id from metadata WHERE file_hash = (SELECT file_hash from files WHERE id = $1)",
        file_id
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .id
    .to_string();

    let res = app
        .oneshot(
            Request::post(format!("/delete/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);

    let res = sqlx::query!("SELECT COUNT(*) FROM files WHERE id = $1", file_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert!(res.count.unwrap() == 0);

    let finish_dir = PathBuf::from("test-data/finished");
    let path = finish_dir.join(metadata_id);

    let mut deleted = false;
    for _ in 0..50 {
        if !tokio::fs::try_exists(&path).await.unwrap() {
            deleted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(
        deleted,
        "blob directory was not deleted: {}",
        path.display()
    );
}

#[sqlx::test]
async fn delete_not_unique_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let payload = b"hello world";
    let filename = "hello.txt";
    upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;
    let file_id = upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;

    let metadata_id = sqlx::query!(
        "SELECT id from metadata WHERE file_hash = (SELECT file_hash from files WHERE id = $1)",
        file_id
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .id
    .to_string();

    let res = app
        .oneshot(
            Request::post(format!("/delete/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);

    let res = sqlx::query!("SELECT COUNT(*) FROM files WHERE id = $1", file_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert!(res.count.unwrap() == 0);

    let finish_dir = PathBuf::from("test-data/finished");
    let path = finish_dir.join(metadata_id);

    let mut deleted = false;
    for _ in 0..50 {
        if !tokio::fs::try_exists(&path).await.unwrap() {
            deleted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!deleted, "blob directory was deleted: {}", path.display());
}

#[sqlx::test]
async fn delete_not_found_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let payload = b"hello world";
    let filename = "hello.txt";
    let file_id = upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;

    sqlx::query!("DELETE FROM files WHERE id = $1", file_id)
        .execute(&pool)
        .await
        .unwrap();

    let res = app
        .oneshot(
            Request::post(format!("/delete/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn delete_while_downloading_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let mut data = vec![0u8; 3 * 1024 * 1024];
    let mut rng: StdRng = rand::make_rng();
    rng.fill_bytes(&mut data);

    let file_id = upload_bytes(app.clone(), &pool, acc_tok, "concurrent.bin", &data).await;

    let metadata_id = sqlx::query!(
        "SELECT id FROM metadata WHERE file_hash = (SELECT file_hash FROM files WHERE id = $1)",
        file_id
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .id
    .to_string();
    let path = PathBuf::from("test-data/finished").join(metadata_id);

    let download_res = send_download(app.clone(), acc_tok, file_id).await;
    assert_eq!(download_res.status(), StatusCode::OK);

    let delete_status = send_delete(app.clone(), acc_tok, file_id).await;
    assert_eq!(delete_status, StatusCode::OK);

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        tokio::fs::try_exists(&path).await.unwrap(),
        "blob was deleted while download was still open: {}",
        path.display()
    );

    let body = to_bytes(download_res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(Sha256::digest(&body), Sha256::digest(&data));
    assert_eq!(body.as_ref(), data.as_slice());

    let mut deleted = false;
    for _ in 0..50 {
        if !tokio::fs::try_exists(&path).await.unwrap() {
            deleted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert!(
        deleted,
        "blob was not deleted after download finished: {}",
        path.display()
    );
}
