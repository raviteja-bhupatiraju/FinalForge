//! $NAME: a REST API of to-do items kept in memory, on axum.
//!
//! - `GET /todos` lists them, `POST /todos` adds one (`{"title": "..."}`)
//! - `GET`, `PUT` (`{"title": "...", "done": true}`, both optional) and
//!   `DELETE /todos/{id}` read, change and remove one
//! - `GET /health` answers `ok`

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

/// A to-do item, as the API sends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub id: u64,
    pub title: String,
    pub done: bool,
}

/// The body of `POST /todos`.
#[derive(Debug, Deserialize)]
pub struct NewTodo {
    pub title: String,
}

/// The body of `PUT /todos/{id}`: what to change.
#[derive(Debug, Deserialize)]
pub struct TodoChange {
    pub title: Option<String>,
    pub done: Option<bool>,
}

/// The items (a database would take its place).
#[derive(Default)]
struct Store {
    last_id: u64,
    todos: BTreeMap<u64, Todo>,
}

type Db = Arc<Mutex<Store>>;

/// The API's routes, each with its handler; its own empty store.
pub fn app() -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/todos", get(list).post(create))
        .route("/todos/{id}", get(read).put(update).delete(remove))
        .with_state(Db::default())
}

async fn list(State(db): State<Db>) -> Json<Vec<Todo>> {
    Json(db.lock().unwrap().todos.values().cloned().collect())
}

async fn create(State(db): State<Db>, Json(new): Json<NewTodo>) -> Result<(StatusCode, Json<Todo>), (StatusCode, String)> {
    if new.title.trim().is_empty() {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "the title is empty".into()));
    }
    let mut store = db.lock().unwrap();
    store.last_id += 1;
    let todo = Todo { id: store.last_id, title: new.title, done: false };
    store.todos.insert(todo.id, todo.clone());
    Ok((StatusCode::CREATED, Json(todo)))
}

async fn read(State(db): State<Db>, Path(id): Path<u64>) -> Result<Json<Todo>, StatusCode> {
    db.lock().unwrap().todos.get(&id).cloned().map(Json).ok_or(StatusCode::NOT_FOUND)
}

async fn update(State(db): State<Db>, Path(id): Path<u64>, Json(change): Json<TodoChange>) -> Result<Json<Todo>, StatusCode> {
    let mut store = db.lock().unwrap();
    let todo = store.todos.get_mut(&id).ok_or(StatusCode::NOT_FOUND)?;
    if let Some(title) = change.title {
        todo.title = title;
    }
    if let Some(done) = change.done {
        todo.done = done;
    }
    Ok(Json(todo.clone()))
}

async fn remove(State(db): State<Db>, Path(id): Path<u64>) -> StatusCode {
    match db.lock().unwrap().todos.remove(&id) {
        Some(_) => StatusCode::NO_CONTENT,
        None => StatusCode::NOT_FOUND,
    }
}
