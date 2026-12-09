use axum::http::StatusCode;
use axum::{
    body::Body,
    http::{Request, header},
};
use tower::ServiceExt;

use crate::routers::get_test_router;
use crate::tests::shared_utils::{get_login_response, get_register_response, response_deserialize};

#[tokio::test]
async fn get_init_response() {
    let app = get_test_router().await;

    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let login_response = get_login_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(login_response.status(), StatusCode::OK);

    let tokens = response_deserialize(login_response).await;

    let acc_tok = tokens["access_token"].as_str().unwrap_or("");
    let res = app
        .oneshot(
            Request::post("/upload/start")
                .header(header::CONTENT_TYPE, "application/json")
                .header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", acc_tok),
                )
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

    assert_eq!(res.status(), StatusCode::CREATED)
}
