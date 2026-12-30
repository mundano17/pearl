use axum::{
    body::Body,
    extract::Request,
    http::{StatusCode, header},
};
use serde_json::from_value;
use sqlx::PgPool;
use tower::ServiceExt;

use crate::{
    routers::test_router,
    tests::shared_utils::{
        auth_setup, get_login_response, get_register_response, response_deserialize, upload_bytes,
    },
};

#[derive(Debug, PartialEq, serde::Deserialize)]
pub struct SearchResponse {
    id: i32,
    file_name: String,
    file_size: i64,
}

#[sqlx::test]
async fn search_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let payload = b"hello world";
    let filename = "hello.txt";
    let file_id = upload_bytes(app.clone(), &pool, acc_tok, filename, payload).await;

    let res = app
        .oneshot(
            Request::post("/search/")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);

    let search_response: Vec<SearchResponse> = from_value(response_deserialize(res).await).unwrap();

    assert_eq!(
        search_response[0],
        SearchResponse {
            id: file_id,
            file_name: "hello.txt".into(),
            file_size: payload.len() as i64,
        }
    );
}

#[sqlx::test]
async fn search_multiple_files_test(pool: PgPool) {
    let app = test_router(pool.clone()).await;
    let tokens = auth_setup(app.clone()).await;
    let acc_tok = tokens["access_token"].as_str().unwrap();

    let id_c = upload_bytes(app.clone(), &pool, acc_tok, "c.txt", b"ccc").await;
    let id_a = upload_bytes(app.clone(), &pool, acc_tok, "a.txt", b"a").await;
    let id_b = upload_bytes(app.clone(), &pool, acc_tok, "b.txt", b"bb").await;

    let expected_all = vec![
        SearchResponse {
            id: id_a,
            file_name: "a.txt".into(),
            file_size: 1,
        },
        SearchResponse {
            id: id_b,
            file_name: "b.txt".into(),
            file_size: 2,
        },
        SearchResponse {
            id: id_c,
            file_name: "c.txt".into(),
            file_size: 3,
        },
    ];

    let res = app
        .clone()
        .oneshot(
            Request::post("/search/")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let all: Vec<SearchResponse> = from_value(response_deserialize(res).await).unwrap();
    assert_eq!(all, expected_all);

    // Page 1: limit=2, offset=0
    let res = app
        .clone()
        .oneshot(
            Request::post("/search/?limit=2&offset=0")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let page1: Vec<SearchResponse> = from_value(response_deserialize(res).await).unwrap();
    assert_eq!(page1, expected_all[..2]);

    // Page 2: limit=2, offset=2
    let res = app
        .clone()
        .oneshot(
            Request::post("/search/?limit=2&offset=2")
                .header(header::AUTHORIZATION, format!("Bearer {}", acc_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let page2: Vec<SearchResponse> = from_value(response_deserialize(res).await).unwrap();
    assert_eq!(page2, expected_all[2..]);

    let reg = get_register_response(app.clone(), "other@email.com", "newPassword@123").await;
    assert_eq!(reg.status(), StatusCode::CREATED);
    let login = get_login_response(app.clone(), "other@email.com", "newPassword@123").await;
    assert_eq!(login.status(), StatusCode::OK);
    let other_tokens = response_deserialize(login).await;
    let other_tok = other_tokens["access_token"].as_str().unwrap();

    let res = app
        .oneshot(
            Request::post("/search/")
                .header(header::AUTHORIZATION, format!("Bearer {}", other_tok))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let other_files: Vec<SearchResponse> = from_value(response_deserialize(res).await).unwrap();
    assert!(other_files.is_empty());
}
