//! The API's tests: requests go straight to the router (tower's
//! `oneshot`), with no network.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// Sends a request; the status and the JSON answer (Null when none).
async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn create_read_update_delete() {
    let app = $ID::app();
    let (status, todo) = send(&app, "POST", "/todos", Some(json!({"title": "Write tests"}))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(todo, json!({"id": 1, "title": "Write tests", "done": false}));

    let (status, todo) = send(&app, "GET", "/todos/1", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(todo["title"], "Write tests");

    let (status, todo) = send(&app, "PUT", "/todos/1", Some(json!({"done": true}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(todo["done"], true);

    let (_, all) = send(&app, "GET", "/todos", None).await;
    assert_eq!(all.as_array().unwrap().len(), 1);

    let (status, _) = send(&app, "DELETE", "/todos/1", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(&app, "GET", "/todos/1", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_empty_title_is_refused() {
    let (status, _) = send(&$ID::app(), "POST", "/todos", Some(json!({"title": "  "}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn unknown_items_are_not_found() {
    let app = $ID::app();
    assert_eq!(send(&app, "PUT", "/todos/9", Some(json!({"done": true}))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(send(&app, "DELETE", "/todos/9", None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn health() {
    let response = $ID::app().oneshot(Request::get("/health").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
