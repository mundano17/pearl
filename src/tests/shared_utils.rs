use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;

const TEST_CHUNK_SIZE: usize = 500 * 1024;

pub async fn upload_bytes(
    app: Router,
    pool: &PgPool,
    acc_tok: &str,
    filename: &str,
    data: &[u8],
) -> i32 {
    let filehash = hex::encode(Sha256::digest(data));

    let start_res = app
        .clone()
        .oneshot(
            Request::post("/upload/start")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::from(
                    json!({
                        "filename": filename,
                        "filesize": data.len() as i64,
                        "filehash": filehash,
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start_res.status(), StatusCode::OK);
    let upload_body = response_deserialize(start_res).await;
    let upload_id = upload_body["upload_id"].as_str().unwrap();

    for (chunk_idx, chunk) in data.chunks(TEST_CHUNK_SIZE).enumerate() {
        let offset = (chunk_idx * TEST_CHUNK_SIZE) as u64;
        let chunk_hash = hex::encode(Sha256::digest(chunk));
        let add_res = app
            .clone()
            .oneshot(
                Request::post(format!("/upload/{}/add", upload_id))
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                    .header("content-digest", chunk_hash)
                    .header("x-chunk-offset", offset.to_string())
                    .body(Body::from(chunk.to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(add_res.status(), StatusCode::OK);
    }

    let finish_res = app
        .oneshot(
            Request::post(format!("/upload/{}/finish", upload_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(finish_res.status(), StatusCode::OK);

    let file_row = sqlx::query!("SELECT id FROM files WHERE file_hash = $1", filehash)
        .fetch_one(pool)
        .await
        .unwrap();
    file_row.id
}

pub async fn send_download(app: Router, acc_tok: &str, file_id: i32) -> Response {
    app.oneshot(
        Request::post(format!("/download/{}", file_id))
            .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap()
}

pub async fn send_delete(app: Router, acc_tok: &str, file_id: i32) -> StatusCode {
    let res = app
        .oneshot(
            Request::post(format!("/delete/{}", file_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    res.status()
}

pub async fn auth_setup(app: Router) -> Value {
    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let login_response = get_login_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(login_response.status(), StatusCode::OK);

    response_deserialize(login_response).await
}

pub async fn get_register_response(app: Router, email: &str, password: &str) -> Response {
    app.oneshot(
        Request::post("/users/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json_internal!({
                    "email": email, "password": password
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await
    .unwrap()
}

pub async fn get_login_response(app: Router, email: &str, password: &str) -> Response {
    app.oneshot(
        Request::post("/users/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!(
                            {"email": email ,"password": password })
                .to_string(),
            ))
            .unwrap(),
    )
    .await
    .unwrap()
}

pub async fn response_deserialize(res: Response<Body>) -> Value {
    let body_bytes = to_bytes(res.into_body(), usize::MAX)
        .await
        .expect("Failed to read response body");

    serde_json::from_slice(&body_bytes).expect("Failed to deserialize JSON response")
}
