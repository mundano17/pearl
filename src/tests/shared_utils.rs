use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};
use tower::ServiceExt;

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
