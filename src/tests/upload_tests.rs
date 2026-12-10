use axum::Router;
use axum::http::StatusCode;
use axum::{
    body::Body,
    http::{Request, header},
};
use serde_json::Value;
use tower::ServiceExt;

use crate::routers::get_test_router;
use crate::tests::shared_utils::{get_login_response, get_register_response, response_deserialize};

// TODO: port this over to shared utils

async fn auth_setup(app: Router) -> Value {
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

#[tokio::test]
async fn get_init_response() {
    let app = get_test_router().await;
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

#[tokio::test]
async fn get_cancel_response() {
    let app = get_test_router().await;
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
