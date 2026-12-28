use std::io::SeekFrom;

use axum::Router;
use axum::http::StatusCode;
use axum::{
    body::Body,
    http::{Request, header},
};
use rand::Rng;
use rand::rngs::StdRng;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::fs::File;
use tokio::io::{self, AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tower::ServiceExt;

use crate::routers::{get_router, test_router};
use crate::tests::shared_utils::{get_login_response, get_register_response, response_deserialize};

async fn auth_setup(app: Router) -> Value {
    #[sqlx::test]
    async fn finish_upload_test(pool: PgPool) {
        let app = test_router(pool.clone()).await;
        let tokens = auth_setup(app.clone()).await;
        let acc_tok = tokens["access_token"].as_str().unwrap_or("");

        let file_size: usize = 4 * 1024 * 1024;
        let filename = "finish_test_file.bin";
        let test_file_path = "test-data/finish_test_file.bin";
        generate_test_file(test_file_path, file_size)
            .await
            .expect("Failed to generate test file");

        let hash = sha256_file(test_file_path)
            .await
            .expect("Failed to compute SHA-256 hash");

        let upload_body = upload_setup_body(
            app.clone(),
            acc_tok,
            serde_json::json!({
                "filename": filename,
                "filesize": file_size,
                "filehash": hash,
            })
            .to_string(),
        )
        .await;

        let upload_id = upload_body["upload_id"].as_str().unwrap();

        let mut file = File::open(test_file_path)
            .await
            .expect("Failed to open test file");
        let mut buffer = vec![0u8; CHUNK_SIZE];
        let mut offset: u64 = 0;

        loop {
            let mut filled = 0;
            while filled < CHUNK_SIZE {
                let bytes_read = file
                    .read(&mut buffer[filled..])
                    .await
                    .expect("Failed to read from test file");
                if bytes_read == 0 {
                    break;
                }
                filled += bytes_read;
            }

            if filled == 0 {
                break;
            }

            let status = send_chunk_request(
                app.clone(),
                acc_tok,
                upload_id,
                buffer[..filled].to_vec(),
                offset,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            offset += filled as u64;
        }

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/upload/{}/finish", upload_id))
                    .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let up_uuid = uuid::Uuid::parse_str(upload_id).unwrap();
        let upload_row = sqlx::query!("SELECT status FROM upload WHERE upload_id = $1", up_uuid)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(upload_row.status, "COMPLETED");

        let meta_row = sqlx::query!(
            "SELECT id, ref_count FROM metadata WHERE file_hash = $1",
            hash
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(meta_row.ref_count, 1);

        let file_row = sqlx::query!(
            "SELECT file_name, file_size, file_hash FROM files WHERE file_hash = $1",
            hash
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(file_row.file_name, filename);
        assert_eq!(file_row.file_size, file_size as i64);
        assert_eq!(file_row.file_hash, hash);

        let expected_chunks = (file_size as u64).div_ceil(CHUNK_SIZE as u64);
        for chunk_id in 0..expected_chunks {
            let path = format!("test-data/finished/{}/{}", meta_row.id, chunk_id);
            assert!(
                tokio::fs::try_exists(&path).await.unwrap(),
                "missing finished chunk at {path}"
            );
        }

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/upload/{}/finish", upload_id))
                    .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let meta_row = sqlx::query!("SELECT ref_count FROM metadata WHERE file_hash = $1", hash)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(meta_row.ref_count, 1);

        let file_count = sqlx::query!(
            "SELECT COUNT(*) AS count FROM files WHERE file_hash = $1",
            hash
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(file_count.count.unwrap_or(0), 1);
    }
    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let login_response = get_login_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(login_response.status(), StatusCode::OK);

    response_deserialize(login_response).await
}

async fn upload_setup(app: Router, acc_tok: &str) -> Value {
    let res = app
        .oneshot(
            Request::post("/upload/start")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::from(
                    serde_json::json!(
                    {
                        "filename" : "test",
                        "filesize" : 1234123,
                        "filehash" : "theonehash",
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    response_deserialize(res).await
}

async fn upload_setup_body(app: Router, acc_tok: &str, json_body: String) -> Value {
    let res = app
        .oneshot(
            Request::post("/upload/start")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::from(json_body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    response_deserialize(res).await
}

#[sqlx::test]
async fn get_init_response(pool: PgPool) {
    let app = get_router(pool).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap_or("");
    let res = app
        .oneshot(
            Request::post("/upload/start")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::from(
                    serde_json::json!(
                    {
                        "filename" : "test",
                        "filesize" : 1234123,
                        "filehash" : "theonehash",
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK)
}

#[sqlx::test]
async fn get_cancel_response(pool: PgPool) {
    let app = get_router(pool).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap_or("");
    let upload_body = upload_setup(app.clone(), acc_tok).await;
    let upload_id = upload_body["upload_id"].as_str().unwrap_or("");
    let res = app
        .oneshot(
            Request::post(format!("/upload/{}/cancel", upload_id))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
}

const CHUNK_SIZE: usize = 500 * 1024;

async fn generate_test_file(path: &str, file_size: usize) -> io::Result<()> {
    let mut file = File::create(path).await?;
    let mut rng: StdRng = rand::make_rng();

    let mut remaining = file_size;
    let mut buffer = vec![0u8; CHUNK_SIZE];

    while remaining > 0 {
        let amount = remaining.min(CHUNK_SIZE);

        rng.fill_bytes(&mut buffer[..amount]);
        file.write_all(&buffer[..amount]).await?;

        remaining -= amount;
    }

    file.flush().await?;
    Ok(())
}

async fn sha256_file(path: &str) -> io::Result<String> {
    let mut file = File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];

    loop {
        let bytes_read = file.read(&mut buffer).await?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    let hash = hasher.finalize();
    Ok(hex::encode(hash))
}

async fn send_chunk_request(
    app: Router,
    acc_tok: &str,
    upload_id: &str,
    chunk_data: Vec<u8>,
    offset: u64,
) -> StatusCode {
    let chunk_hash = hex::encode(Sha256::digest(&chunk_data));

    let res = app
        .oneshot(
            Request::post(format!("/upload/{}/add", upload_id))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::from(
                    serde_json::json!(
                    {
                        "chunk_data" : chunk_data,
                        "offset": offset,
                        "chunk_hash": chunk_hash,
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    res.status()
}

#[sqlx::test]
async fn chunk_serial_test(pool: PgPool) {
    let app = get_router(pool).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap_or("");

    let test_file_path = "test-data/test_file.bin";
    generate_test_file(test_file_path, 48 * 1024 * 1024)
        .await
        .expect("Failed to generate test file");

    let hash = sha256_file(test_file_path)
        .await
        .expect("Failed to compute SHA-256 hash");

    let upload_body = upload_setup_body(
        app.clone(),
        acc_tok,
        serde_json::json! ({
        "filename" : "test_file.bin",
        "filesize" : 48 * 1024 * 1024,
        "filehash" : hash,
        })
        .to_string(),
    )
    .await;

    let upload_id = upload_body["upload_id"].as_str().unwrap_or("");

    let mut file = File::open(test_file_path)
        .await
        .expect("Failed to open test file");
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut offset: u64 = 0;
    loop {
        let mut filled = 0;

        while filled < CHUNK_SIZE {
            let bytes_read = file
                .read(&mut buffer[filled..])
                .await
                .expect("Failed to read from test file");
            if bytes_read == 0 {
                break;
            }
            filled += bytes_read;
        }

        if filled == 0 {}

        let status = send_chunk_request(
            app.clone(),
            acc_tok,
            upload_id,
            buffer[..filled].to_vec(),
            offset,
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        offset += filled as u64;
    }
}

#[sqlx::test]
async fn chunk_parallel_test(pool: PgPool) {
    let app = get_router(pool).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap_or("");

    let test_file_path = "test-data/parallel_test_file.bin";
    generate_test_file(test_file_path, 48 * 1024 * 1024)
        .await
        .expect("Failed to generate test file");

    let hash = sha256_file(test_file_path)
        .await
        .expect("Failed to compute SHA-256 hash");

    let upload_body = upload_setup_body(
        app.clone(),
        acc_tok,
        serde_json::json! ({
        "filename" : "parallel_test_file.bin",
        "filesize" : 48 * 1024 * 1024,
        "filehash" : hash,
        })
        .to_string(),
    )
    .await;

    let upload_id = upload_body["upload_id"].as_str().unwrap_or("");

    let mut file = File::open(test_file_path)
        .await
        .expect("Failed to open test file");

    let offsets = (0..48 * 1024 * 1024)
        .step_by(CHUNK_SIZE)
        .collect::<Vec<u64>>();
    let mut tasks = Vec::new();

    for offset in offsets {
        let mut buffer = Vec::with_capacity(CHUNK_SIZE);

        file.seek(SeekFrom::Start(offset))
            .await
            .expect("Failed to seek in test file");

        let bytes_read = (&mut file)
            .take(CHUNK_SIZE as u64)
            .read_to_end(&mut buffer)
            .await
            .expect("Failed to read from test file");

        let chunk_data = buffer[..bytes_read].to_vec();
        let upload_id_clone = upload_id.to_string();
        let acc_tok_clone = acc_tok.to_string();
        let app_clone = app.clone();

        let task = tokio::spawn(async move {
            send_chunk_request(
                app_clone,
                &acc_tok_clone,
                &upload_id_clone,
                chunk_data,
                offset,
            )
            .await
        });

        tasks.push(task);
    }

    for task in tasks {
        let status = task.await.expect("Task panicked");
        assert_eq!(status, StatusCode::OK);
    }
}

#[sqlx::test]
async fn finish_upload_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap_or("");

    let file_size: usize = 20 * 1024 * 1024;
    let filename = "finish_test_file.bin";
    let test_file_path = "test-data/finish_test_file.bin";
    generate_test_file(test_file_path, file_size)
        .await
        .expect("Failed to generate test file");

    let hash = sha256_file(test_file_path)
        .await
        .expect("Failed to compute SHA-256 hash");

    let upload_body = upload_setup_body(
        app.clone(),
        acc_tok,
        serde_json::json!({
            "filename": filename,
            "filesize": file_size,
            "filehash": hash,
        })
        .to_string(),
    )
    .await;

    let upload_id = upload_body["upload_id"].as_str().unwrap();

    let mut file = File::open(test_file_path)
        .await
        .expect("Failed to open test file");
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut offset: u64 = 0;

    loop {
        let mut filled = 0;
        while filled < CHUNK_SIZE {
            let bytes_read = file
                .read(&mut buffer[filled..])
                .await
                .expect("Failed to read from test file");
            if bytes_read == 0 {
                break;
            }
            filled += bytes_read;
        }

        if filled == 0 {
            break;
        }

        let status = send_chunk_request(
            app.clone(),
            acc_tok,
            upload_id,
            buffer[..filled].to_vec(),
            offset,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        offset += filled as u64;
    }

    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/upload/{}/finish", upload_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let up_uuid = uuid::Uuid::parse_str(upload_id).unwrap();
    let upload_row = sqlx::query!("SELECT status FROM upload WHERE upload_id = $1", up_uuid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(upload_row.status, "COMPLETED");

    let meta_row = sqlx::query!(
        "SELECT id, ref_count FROM metadata WHERE file_hash = $1",
        hash
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(meta_row.ref_count, 1);

    let file_row = sqlx::query!(
        "SELECT file_name, file_size, file_hash FROM files WHERE file_hash = $1",
        hash
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(file_row.file_name, filename);
    assert_eq!(file_row.file_size, file_size as i64);
    assert_eq!(file_row.file_hash, hash);

    let expected_chunks = (file_size as u64).div_ceil(CHUNK_SIZE as u64);
    for chunk_id in 0..expected_chunks {
        let path = format!("test-data/finished/{}/{}", meta_row.id, chunk_id);
        assert!(
            tokio::fs::try_exists(&path).await.unwrap(),
            "missing finished chunk at {path}"
        );
    }

    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/upload/{}/finish", upload_id))
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let meta_row = sqlx::query!("SELECT ref_count FROM metadata WHERE file_hash = $1", hash)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(meta_row.ref_count, 1);

    let file_count = sqlx::query!(
        "SELECT COUNT(*) AS count FROM files WHERE file_hash = $1",
        hash
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(file_count.count.unwrap_or(0), 1);
}
