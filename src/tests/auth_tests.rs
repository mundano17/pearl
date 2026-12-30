use axum::Router;
use axum::http::{Response, StatusCode};
use axum::{
    body::Body,
    http::{Request, header},
};
use sqlx::PgPool;
use tower::ServiceExt;

use crate::routers::test_router;
use crate::tests::shared_utils::{get_login_response, get_register_response, response_deserialize};

#[sqlx::test]
async fn test_register(pool: PgPool) {
    let app = test_router(pool.clone()).await;

    let register_response =
        get_register_response(app.clone(), "test@email.com", "newPassword@123").await;
    assert_eq!(register_response.status(), StatusCode::CREATED);

    let rec = sqlx::query!(
        "SELECT COUNT(*) FROM users WHERE email = $1",
        "test@email.com"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(rec.count.unwrap(), 1);

    let re_register_response =
        get_register_response(app, "test@email.com", "newPassword@123").await;
    assert_eq!(re_register_response.status(), StatusCode::CONFLICT);
}

#[sqlx::test]
async fn test_login(pool: PgPool) {
    let app = test_router(pool).await;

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

    app.oneshot(
        Request::post("/users/rotate")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(payload))
            .unwrap(),
    )
    .await
    .unwrap()
}

#[sqlx::test]
async fn test_rotate(pool: PgPool) {
    let app = test_router(pool).await;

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
