use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use rand::Rng;
use rand::rngs::StdRng;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;

use crate::routers::test_router;
use crate::tests::shared_utils::{
    auth_setup, get_login_response, get_register_response, response_deserialize, upload_bytes,
};

#[sqlx::test]
async fn download_hello_world_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let payload = b"hello world";
    let filename = "hello.txt";
    let file_id = upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;

    let res = app
        .oneshot(
            Request::post(format!("/download/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/octet-stream"
    );
    assert_eq!(
        res.headers().get(header::CONTENT_LENGTH).unwrap(),
        &payload.len().to_string()
    );
    assert_eq!(
        res.headers().get(header::CONTENT_DISPOSITION).unwrap(),
        "attachment; filename=\"hello.txt\""
    );

    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    assert_eq!(body.as_ref(), payload);
}

#[sqlx::test]
async fn download_multi_chunk_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let mut data = vec![0u8; 3 * 1024 * 1024];
    let mut rng: StdRng = rand::make_rng();
    rng.fill_bytes(&mut data);

    let file_id = upload_bytes(app.clone(), &pool, acc_tok, "multi.bin", &data).await;

    let res = app
        .oneshot(
            Request::post(format!("/download/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get(header::CONTENT_LENGTH).unwrap(),
        &data.len().to_string()
    );

    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    assert_eq!(Sha256::digest(&body), Sha256::digest(&data));
    assert_eq!(body.as_ref(), data.as_slice());
}

#[sqlx::test]
async fn download_wrong_user_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let owner_tok = tokens["access_token"].as_str().unwrap();

    let file_id = upload_bytes(app.clone(), &pool, owner_tok, "secret.txt", b"secret").await;

    let reg = get_register_response(app.clone(), "other@email.com", "newPassword@123").await;
    assert_eq!(reg.status(), StatusCode::CREATED);
    let login = get_login_response(app.clone(), "other@email.com", "newPassword@123").await;
    assert_eq!(login.status(), StatusCode::OK);
    let other_tokens = response_deserialize(login).await;
    let other_tok = other_tokens["access_token"].as_str().unwrap();

    let res = app
        .oneshot(
            Request::post(format!("/download/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", other_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert!(!res.status().is_success());
}
