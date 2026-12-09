use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::header,
    response::Response,
};
use serde_json::{Value, json};
use tower::ServiceExt;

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
