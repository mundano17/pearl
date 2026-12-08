use axum::Router;
use axum::body::to_bytes;
use axum::http::{Response, StatusCode};
use axum::{
    body::Body,
    http::{Request, header},
};
use serde_json::Value;
use tower::ServiceExt;

use crate::get_test_router;

#[cfg(test)]
async fn get_register_response(app: Router, email: &str, password: &str) -> Response<Body> {
    let register_response = app
        .oneshot(
            Request::post("/users/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!(
                            {"email": email,"password":password})
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    register_response
}

async fn get_login_response(app: Router, email: &str, password: &str) -> Response<Body> {
    let login_response = app
        .oneshot(
            Request::post("/users/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!(
                            {"email": email ,"password": password })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    login_response
}

#[tokio::test]
async fn test_register() {
    let app = get_test_router().await;

    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let re_register_response =
        get_register_response(app, "test@email.com", "newPassword@123").await;
    assert_eq!(re_register_response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_login() {
    let app = get_test_router().await;

    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let login_response = get_login_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(login_response.status(), StatusCode::OK);

    let fail_login_password_response =
        get_login_response(app.clone(), "test@email.com", "newPassword@13").await;
    assert_eq!(
        fail_login_password_response.status(),
        StatusCode::UNAUTHORIZED
    );

    let fail_login_email_response =
        get_login_response(app.clone(), "test@emal.com", "newPassword@123").await;
    assert_eq!(fail_login_email_response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_rotate() {
    let app = get_test_router().await;

    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let login_response = get_login_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(login_response.status(), StatusCode::OK);

    let tokens = response_deserialize(login_response).await;
    let rotate_response = get_rotate_response(
        app.clone(),
        tokens["access_token"].as_str().unwrap(),
        tokens["refresh_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(rotate_response.status(), StatusCode::OK);

    let re_rotate_response = get_rotate_response(
        app,
        tokens["access_token"].as_str().unwrap(),
        tokens["refresh_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(re_rotate_response.status(), StatusCode::UNAUTHORIZED);
}

async fn response_deserialize(res: Response<Body>) -> Value {
    let body_bytes = to_bytes(res.into_body(), usize::MAX)
        .await
        .expect("Failed to read response body");

    serde_json::from_slice(&body_bytes).expect("Failed to deserialize JSON response")
}

async fn get_rotate_response(
    app: Router,
    access_token: &str,
    refresh_token: &str,
) -> Response<Body> {
    let payload = serde_json::json!({
        "access_token": access_token,
        "refresh_token": refresh_token
    })
    .to_string();

    let rotate_response = app
        .oneshot(
            Request::post("/users/rotate")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    rotate_response
}
