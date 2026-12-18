//! `RestClient`: HTTP requests from a form, with the answer as an event.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::auth::AuthProvider;
use ccl::component::{ComponentBase, ComponentId, Operation};
use ccl::db::memory::{Json, parse_json};
use ccl::db::memory::{json_string, json_value};
use ccl::db::updates::UpdateStatus;
use ccl::db::{DataSet, MemDataSet};
use ccl::prelude::*;

use crate::http::{self, Request, Response};

/// `OnResponse`: a 2xx answer.
#[derive(Clone, Debug, Default)]
pub struct ResponseArgs {
    pub status: i64,
    pub body: String,
    /// Answered from the `CacheSeconds` cache, not the network.
    pub from_cache: bool,
}

/// `OnError`: no answer (`Status` 0) or a non-2xx one (`Body` has it).
#[derive(Clone, Debug, Default)]
pub struct ErrorArgs {
    pub message: String,
    pub status: i64,
    pub body: String,
}

/// `OnBeforeRequest`: change anything; set `Cancel` to not send.
#[derive(Clone, Debug, Default)]
pub struct RequestArgs {
    pub method: String,
    pub url: String,
    /// `Name: Value` lines.
    pub headers: Vec<String>,
    pub body: String,
    pub cancel: bool,
}

/// `OnApplied`: `ApplyUpdates` sent every change.
#[derive(Clone, Debug, Default)]
pub struct AppliedArgs {
    pub count: i64,
}

/// `RestClient`: `BaseUrl`, `Headers`, `TimeoutMs`, `Retries`,
/// `CacheSeconds`; `Get`, `Post`, `Put`, `Delete` or `Execute`; the answer
/// comes to `OnResponse` (2xx) or `OnError`, on the UI thread.  With
/// `Async` off the call waits and the events fire before it returns.
pub struct RestClient {
    base: ComponentBase,
    pub base_url: String,
    /// `Name: Value` lines sent with every request.
    pub headers: Vec<String>,
    pub timeout_ms: i64,
    pub retries: i64,
    pub retry_delay_ms: i64,
    /// GET answers newer than this are served from memory; 0 = off.
    pub cache_seconds: i64,
    pub user_agent: String,
    pub async_mode: bool,
    /// `DataSet`: a `MemDataSet` that every 2xx answer fills (JSON: an array
    /// of objects, or the array `RootPath` names).
    pub data_set: Option<ComponentId>,
    /// `RootPath`: where the records are in the answer, `data.items` or
    /// `/data/items` (names, and numbers for array positions); empty: the
    /// whole answer.
    pub root_path: String,
    /// `Auth`: an `AuthProvider` whose credentials every request carries.
    pub auth: Option<ComponentId>,
    /// `Resource`: the collection `ApplyUpdates` writes to (`/users`).
    pub resource: String,
    /// `KeyField`: the field that names a record in the path (`/users/7`).
    pub key_field: String,
    /// Bumped by every send and by `Cancel`: an answer of an older one is dropped.
    generation: u64,
    busy: bool,
    last: Option<Response>,
    cache: HashMap<String, (Instant, Response)>,
    pub on_response: Event<ResponseArgs>,
    pub on_error: Event<ErrorArgs>,
    pub on_before_request: Event<RequestArgs>,
    pub on_applied: Event<AppliedArgs>,
}

impl std::fmt::Debug for RestClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RestClient({})", self.base_url)
    }
}

impl Default for RestClient {
    fn default() -> Self {
        RestClient {
            base: ComponentBase::default(),
            base_url: String::new(),
            headers: Vec::new(),
            timeout_ms: 30_000,
            retries: 0,
            retry_delay_ms: 500,
            cache_seconds: 0,
            user_agent: "FinalForge-RestClient".to_string(),
            async_mode: true,
            data_set: None,
            root_path: String::new(),
            auth: None,
            resource: String::new(),
            key_field: "id".to_string(),
            generation: 0,
            busy: false,
            last: None,
            cache: HashMap::new(),
            on_response: Event::new(),
            on_error: Event::new(),
            on_before_request: Event::new(),
            on_applied: Event::new(),
        }
    }
}

ccl::impl_component!(RestClient, class = "RestClient", base = base);

impl Component for RestClient {
    fn before_destruction(&mut self, _app: &mut App) {
        self.generation += 1;
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self.data_set == Some(component) {
                self.data_set = None;
            }
            if self.auth == Some(component) {
                self.auth = None;
            }
        }
    }
}

impl RestClient {
    pub fn get(&mut self, app: &mut App, path: &str) {
        self.execute(app, "GET", path, "");
    }
    pub fn post(&mut self, app: &mut App, path: &str, body: &str) {
        self.execute(app, "POST", path, body);
    }
    pub fn put(&mut self, app: &mut App, path: &str, body: &str) {
        self.execute(app, "PUT", path, body);
    }
    pub fn delete(&mut self, app: &mut App, path: &str) {
        self.execute(app, "DELETE", path, "");
    }

    /// A GET whose answer fills `target` (a `MemDataSet`) instead of `DataSet`.
    pub fn get_into(&mut self, app: &mut App, path: &str, target: ComponentId) {
        self.execute_into(app, "GET", path, "", Some(target));
    }

    /// Sends `method` to `BaseUrl` + `path` (a full URL is used as it is).
    pub fn execute(&mut self, app: &mut App, method: &str, path: &str, body: &str) {
        self.execute_into(app, method, path, body, self.data_set);
    }

    fn execute_into(
        &mut self,
        app: &mut App,
        method: &str,
        path: &str,
        body: &str,
        target: Option<ComponentId>,
    ) {
        let mut args = RequestArgs {
            method: method.to_ascii_uppercase(),
            url: http::join_url(&self.base_url, path),
            headers: self.headers.clone(),
            body: body.to_string(),
            cancel: false,
        };
        ccl::fire!(self.on_before_request, app, self, &mut args);
        if args.cancel {
            return;
        }
        let ttl = Duration::from_secs(self.cache_seconds.max(0) as u64);
        let cache_key = (args.method == "GET" && !ttl.is_zero()).then(|| args.url.clone());
        if let Some(key) = &cache_key
            && let Some((at, r)) = self.cache.get(key)
            && at.elapsed() < ttl
        {
            let r = r.clone();
            self.deliver(app, Ok(r), true, target);
            return;
        }
        let req = self.make_request(app, args.method, args.url, &args.headers, args.body);
        self.generation += 1;
        let generation = self.generation;
        self.busy = true;
        if !self.async_mode {
            let result = http::perform(&req);
            self.finished(app, generation, cache_key, target, result);
            return;
        }
        let me = self.base.id();
        let sender = app.sender();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| http::perform(&req))
                .unwrap_or_else(|_| Err("the request thread panicked".to_string()));
            sender.queue(move |app| {
                app.with_taken_as::<RestClient, _>(me, |app, c| {
                    c.finished(app, generation, cache_key, target, result)
                });
            });
        });
    }

    fn make_request(
        &self,
        app: &App,
        method: String,
        url: String,
        headers: &[String],
        body: String,
    ) -> Request {
        Request {
            method,
            url,
            headers: http::parse_headers(headers),
            body,
            timeout_ms: self.timeout_ms.max(0) as u64,
            user_agent: self.user_agent.clone(),
            retries: self.retries.max(0) as u32,
            retry_delay_ms: self.retry_delay_ms.max(0) as u64,
            auth: self
                .auth
                .and_then(|id| app.get::<AuthProvider>(id))
                .map(AuthProvider::resolver),
        }
    }

    /// Sends the `DataSet`'s cached changes to `Resource`: a POST for each
    /// inserted record, a PUT to `Resource/<KeyField>` for each changed one
    /// and a DELETE for each deleted one, in that order, stopping at the
    /// first failure (`OnError`; the changes stay pending).  When all were
    /// sent the dataset's changes are committed and `OnApplied` fires.  The
    /// `MemDataSet` needs `CachedUpdates` on while the user edits.
    pub fn apply_updates(&mut self, app: &mut App) {
        let Some(ds) = self.data_set else {
            return self.fail(app, "DataSet is not set".into());
        };
        if self.resource.trim().is_empty() {
            return self.fail(app, "Resource is empty".into());
        }
        // The changes of a send in flight would be sent twice (EXT-20).
        if self.busy {
            return self.fail(app, "a request is in flight".into());
        }
        let Some((delta, sent_changes)) = app.with_taken_as::<MemDataSet, _>(ds, |_a, d| {
            (d.core().delta(), d.core().change_count())
        }) else {
            return self.fail(app, "DataSet is not a MemDataSet, or is busy".into());
        };
        let key = self.key_field.trim().to_ascii_lowercase();
        let Some(key_at) = delta
            .fields
            .iter()
            .position(|f| f.name.to_ascii_lowercase() == key)
        else {
            return self.fail(
                app,
                format!(
                    "KeyField '{}' is not a field of the DataSet",
                    self.key_field
                ),
            );
        };
        let object = |values: &[ccl::db::FieldValue]| {
            let pairs: Vec<String> = delta
                .fields
                .iter()
                .zip(values)
                .map(|(f, v)| format!("{}:{}", json_string(&f.name), json_value(v)))
                .collect();
            format!("{{{}}}", pairs.join(","))
        };
        let path_of = |values: &[ccl::db::FieldValue]| {
            format!(
                "{}/{}",
                self.resource.trim_end_matches('/'),
                values
                    .get(key_at)
                    .map(|v| path_segment(&v.display()))
                    .unwrap_or_default()
            )
        };
        let mut calls: Vec<(String, String, String)> = Vec::new();
        for r in delta
            .records
            .iter()
            .filter(|r| r.status == UpdateStatus::Inserted)
        {
            calls.push(("POST".into(), self.resource.clone(), object(&r.values)));
        }
        for r in delta
            .records
            .iter()
            .filter(|r| r.status == UpdateStatus::Modified)
        {
            calls.push((
                "PUT".into(),
                path_of(r.old.as_deref().unwrap_or(&r.values)),
                object(&r.values),
            ));
        }
        for r in &delta.deleted {
            calls.push(("DELETE".into(), path_of(&r.values), String::new()));
        }
        if calls.is_empty() {
            return ccl::fire!(self.on_applied, app, self, &mut AppliedArgs { count: 0 });
        }
        let headers = self.headers.clone();
        let requests: Vec<Request> = calls
            .into_iter()
            .map(|(m, p, b)| {
                self.make_request(app, m, http::join_url(&self.base_url, &p), &headers, b)
            })
            .collect();
        self.generation += 1;
        let generation = self.generation;
        self.busy = true;
        // Err: how many requests went through, and why the next did not.
        let work = move || -> Result<usize, (usize, String)> {
            for (i, req) in requests.iter().enumerate() {
                let r = http::perform(req).map_err(|e| (i, e))?;
                if !r.ok() {
                    return Err((
                        i,
                        format!(
                            "{} {} answered HTTP {} (change {} of {})",
                            req.method,
                            req.url,
                            r.status,
                            i + 1,
                            requests.len()
                        ),
                    ));
                }
            }
            Ok(requests.len())
        };
        if !self.async_mode {
            let result = work();
            return self.updates_sent(app, generation, ds, sent_changes, result);
        }
        let (me, sender) = (self.base.id(), app.sender());
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(work)
                .unwrap_or_else(|_| Err((0, "the request thread panicked".to_string())));
            sender.queue(move |app| {
                app.with_taken_as::<RestClient, _>(me, |app, c| {
                    c.updates_sent(app, generation, ds, sent_changes, result)
                });
            });
        });
    }

    fn updates_sent(
        &mut self,
        app: &mut App,
        generation: u64,
        ds: ComponentId,
        sent_changes: usize,
        result: Result<usize, (usize, String)>,
    ) {
        if generation != self.generation {
            return;
        }
        self.busy = false;
        match result {
            Ok(count) => {
                // Edits made while the requests were in flight were not sent:
                // committing would mark them as applied (EXT-20).
                let now = app.with_taken_as::<MemDataSet, _>(ds, |_a, d| d.core().change_count());
                if now.is_some_and(|n| n != sent_changes) {
                    return self.fail(app, "the DataSet was edited while its changes were being sent; they are on the server but still marked pending: reload the data".into());
                }
                match ccl::db::apply_updates(app, ds) {
                    Ok(()) => ccl::fire!(self.on_applied, app, self, &mut AppliedArgs { count: count as i64 }),
                    Err(message) => self.fail(app, message),
                }
            }
            Err((0, message)) => self.fail(app, message),
            Err((done, message)) => self.fail(app, format!("{message}; the first {done} change(s) were sent and will be sent again by the next ApplyUpdates: reload the data first")),
        }
    }

    fn fail(&mut self, app: &mut App, message: String) {
        ccl::fire!(
            self.on_error,
            app,
            self,
            &mut ErrorArgs {
                message,
                status: 0,
                body: String::new()
            }
        );
    }

    /// Drops the answer of the request in flight (it may still reach the server).
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.busy = false;
    }

    /// A request is in flight.
    pub fn is_busy(&self) -> bool {
        self.busy
    }
    /// The status of the last answer (0: none yet).
    pub fn last_status(&self) -> i64 {
        self.last.as_ref().map_or(0, |r| r.status as i64)
    }
    /// The body of the last answer.
    pub fn last_body(&self) -> &str {
        self.last.as_ref().map_or("", |r| r.body.as_str())
    }
    /// A header of the last answer (case does not matter).
    pub fn last_header(&self, name: &str) -> Option<&str> {
        self.last
            .as_ref()?
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    /// Forgets the cached GET answers.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    fn finished(
        &mut self,
        app: &mut App,
        generation: u64,
        cache_key: Option<String>,
        target: Option<ComponentId>,
        result: Result<Response, String>,
    ) {
        if generation != self.generation {
            return;
        }
        self.busy = false;
        if let (Some(key), Ok(r)) = (cache_key, &result)
            && r.ok()
        {
            // Expired answers go as new ones come, so the cache cannot grow without bound.
            let ttl = Duration::from_secs(self.cache_seconds.max(0) as u64);
            self.cache.retain(|_, (at, _)| at.elapsed() < ttl);
            self.cache.insert(key, (Instant::now(), r.clone()));
        }
        self.deliver(app, result, false, target);
    }

    fn deliver(
        &mut self,
        app: &mut App,
        result: Result<Response, String>,
        from_cache: bool,
        target: Option<ComponentId>,
    ) {
        match result {
            Ok(r) => {
                self.last = Some(r.clone());
                if r.ok() {
                    if let Some(ds) = target
                        && let Err(message) = load_records(app, ds, &r.body, &self.root_path)
                    {
                        ccl::fire!(
                            self.on_error,
                            app,
                            self,
                            &mut ErrorArgs {
                                message,
                                status: r.status as i64,
                                body: r.body
                            }
                        );
                        return;
                    }
                    ccl::fire!(
                        self.on_response,
                        app,
                        self,
                        &mut ResponseArgs {
                            status: r.status as i64,
                            body: r.body,
                            from_cache
                        }
                    );
                } else {
                    let message = format!("HTTP {}", r.status);
                    ccl::fire!(
                        self.on_error,
                        app,
                        self,
                        &mut ErrorArgs {
                            message,
                            status: r.status as i64,
                            body: r.body
                        }
                    );
                }
            }
            Err(message) => {
                self.last = None;
                ccl::fire!(
                    self.on_error,
                    app,
                    self,
                    &mut ErrorArgs {
                        message,
                        status: 0,
                        body: String::new()
                    }
                );
            }
        }
    }
}

/// `text` as one URL path segment: everything but the unreserved characters
/// percent-encoded, so a key with `/`, `?`, `#` or spaces names one record.
fn path_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The node of `json` that `path` names (`a.b.0` or `/a/b/0`).
fn descend<'a>(json: &'a Json, path: &str) -> Option<&'a Json> {
    path.split(['.', '/'])
        .filter(|s| !s.is_empty())
        .try_fold(json, |node, key| match node {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            Json::Arr(a) => a.get(key.parse::<usize>().ok()?),
            _ => None,
        })
}

/// Fills the `MemDataSet` `id` from the records in `body` (at `root`).
fn load_records(app: &mut App, id: ComponentId, body: &str, root: &str) -> Result<(), String> {
    let json = parse_json(body)?;
    let node =
        descend(&json, root).ok_or_else(|| format!("RootPath '{root}' is not in the answer"))?;
    let text = node.to_text();
    app.with_taken_as::<MemDataSet, _>(id, |_app, ds| ds.load_from_json(&text))
        .ok_or_else(|| "DataSet is not a MemDataSet, or is busy".to_string())?
}

ccl::published! {
    impl RestClient {
        @base base;
        #[meta(key = true)] BaseUrl: Str (base_url);
        Headers: Strings { get(s) s.headers.clone(); set(s, v) s.headers = v; }
        TimeoutMs: Int (timeout_ms);
        Retries: Int (retries);
        RetryDelayMs: Int (retry_delay_ms);
        CacheSeconds: Int (cache_seconds);
        UserAgent: Str (user_agent);
        Async: Bool (async_mode);
        #[meta(key = true)] DataSet: Ref (data_set);
        RootPath: Str (root_path);
        Auth: Ref (auth);
        #[meta(key = true)] Resource: Str (resource);
        KeyField: Str (key_field);
        OnResponse: Event (on_response);
        OnError: Event (on_error);
        OnBeforeRequest: Event (on_before_request);
        OnApplied: Event (on_applied);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::rc::Rc;

    fn serve(reply: &'static str, times: usize) -> (String, std::thread::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            for _ in 0..times {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).unwrap();
                s.write_all(reply.as_bytes()).unwrap();
            }
            times
        });
        (url, h)
    }

    /// Reads one whole request (headers and the body `Content-Length` names).
    fn read_request(s: &mut std::net::TcpStream) -> String {
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).into_owned();
            if let Some(end) = text.find("\r\n\r\n") {
                let len = text
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if got.len() >= end + 4 + len || n == 0 {
                    return text;
                }
            } else if n == 0 {
                return text;
            }
        }
    }

    /// Like `serve`, answering `times` requests, returning each request's text.
    fn serve_log(
        reply: &'static str,
        times: usize,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            (0..times)
                .map(|_| {
                    let (mut s, _) = listener.accept().unwrap();
                    let req = read_request(&mut s);
                    s.write_all(reply.as_bytes()).unwrap();
                    req
                })
                .collect()
        });
        (url, h)
    }

    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi";
    const GONE: &str =
        "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnone";

    #[test]
    fn blocking_get_fires_on_response_and_caches() {
        let (url, h) = serve(OK, 1);
        let mut app = App::headless();
        let c = app.create::<RestClient>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<RestClient, _>(c, |app, rc| {
            rc.base_url = url;
            rc.async_mode = false;
            rc.cache_seconds = 60;
            let s = seen.clone();
            rc.on_response.add(move |_app, _sender, a| {
                s.borrow_mut()
                    .push((a.status, a.body.clone(), a.from_cache))
            });
            rc.get(app, "/x");
            rc.get(app, "/x");
        });
        assert_eq!(
            *seen.borrow(),
            vec![
                (200, "hi".to_string(), false),
                (200, "hi".to_string(), true)
            ]
        );
        assert_eq!(h.join().unwrap(), 1);
    }

    const USERS: &str = "HTTP/1.1 200 OK\r\nContent-Length: 57\r\nConnection: close\r\n\r\n{\"data\":{\"items\":[{\"id\":1,\"n\":\"Ada\"},{\"id\":2,\"n\":\"Bo\"}]}}";

    #[test]
    fn the_answer_fills_the_data_set() {
        use ccl::db::DataSet;
        let (url, h) = serve(USERS, 1);
        let mut app = App::headless();
        let ds = app.create::<MemDataSet>(None).id();
        let c = app.create::<RestClient>(None);
        let errors = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<RestClient, _>(c, |app, rc| {
            rc.base_url = url;
            rc.async_mode = false;
            rc.data_set = Some(ds);
            rc.root_path = "data.items".into();
            let e = errors.clone();
            rc.on_error
                .add(move |_app, _sender, a| e.borrow_mut().push(a.message.clone()));
            rc.get(app, "/users");
        });
        assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
        let n = app
            .with_taken_as::<MemDataSet, _>(ds, |_app, d| d.core().record_count())
            .unwrap();
        assert_eq!(n, 2);
        h.join().unwrap();
    }

    #[test]
    fn apply_updates_sends_the_changes_and_commits_them() {
        use ccl::db::DataSet;
        let (url, h) = serve_log(OK, 2);
        let mut app = App::headless();
        let ds = app.create::<MemDataSet>(None).id();
        app.with_taken_as::<MemDataSet, _>(ds, |_a, d| {
            d.load_from_json(r#"[{"id":1,"n":"Ada"},{"id":2,"n":"Bo"}]"#)
                .unwrap();
            d.core_mut().set_cached_updates(true);
        });
        ccl::db::set_text(&mut app, ds, "n", "Ada L").unwrap();
        ccl::db::append_record(&mut app, ds, &[None, Some("Cy".into())]).unwrap();
        let c = app.create::<RestClient>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<RestClient, _>(c, |app, rc| {
            rc.base_url = url;
            rc.resource = "/users".into();
            rc.async_mode = false;
            rc.data_set = Some(ds);
            let (a, e) = (seen.clone(), seen.clone());
            rc.on_applied
                .add(move |_app, _s, args| a.borrow_mut().push(format!("applied {}", args.count)));
            rc.on_error
                .add(move |_app, _s, args| e.borrow_mut().push(format!("error {}", args.message)));
            rc.apply_updates(app);
        });
        assert_eq!(*seen.borrow(), vec!["applied 2".to_string()]);
        let log = h.join().unwrap();
        assert!(
            log[0].starts_with("POST /users ") && log[0].contains("\"n\":\"Cy\""),
            "{}",
            log[0]
        );
        assert!(
            log[1].starts_with("PUT /users/1 ") && log[1].contains("Ada L"),
            "{}",
            log[1]
        );
        assert_eq!(
            app.with_taken_as::<MemDataSet, _>(ds, |_a, d| d.core().change_count())
                .unwrap(),
            0
        );
    }

    #[test]
    fn keys_are_one_path_segment() {
        assert_eq!(path_segment("7"), "7");
        assert_eq!(path_segment("a b/c?d"), "a%20b%2Fc%3Fd");
        assert_eq!(path_segment("é"), "%C3%A9");
    }

    #[test]
    fn descend_follows_names_and_positions() {
        let j = parse_json(r#"{"a":{"b":[10,{"c":3}]}}"#).unwrap();
        assert_eq!(descend(&j, "a.b.1.c"), Some(&Json::Int(3)));
        assert_eq!(descend(&j, "/a/b/0"), Some(&Json::Int(10)));
        assert_eq!(descend(&j, ""), Some(&j));
        assert_eq!(descend(&j, "a.x"), None);
    }

    #[test]
    fn non_2xx_is_on_error_with_the_status() {
        let (url, h) = serve(GONE, 1);
        let mut app = App::headless();
        let c = app.create::<RestClient>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<RestClient, _>(c, |app, rc| {
            rc.base_url = url;
            rc.async_mode = false;
            let s = seen.clone();
            rc.on_error.add(move |_app, _sender, a| {
                s.borrow_mut()
                    .push((a.status, a.message.clone(), a.body.clone()))
            });
            rc.get(app, "");
            assert_eq!(rc.last_status(), 404);
        });
        assert_eq!(
            *seen.borrow(),
            vec![(404, "HTTP 404".to_string(), "none".to_string())]
        );
        h.join().unwrap();
    }

    #[test]
    fn an_edit_during_an_async_apply_is_not_committed() {
        // EXT-20
        use ccl::db::DataSet;
        use std::time::{Duration, Instant};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // The server holds the response open until the test has made its edit.
        let (release, released) = std::sync::mpsc::channel::<()>();
        let h = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_request(&mut s);
            let _ = released.recv_timeout(Duration::from_secs(10));
            s.write_all(OK.as_bytes()).unwrap();
        });
        let mut app = App::headless();
        let ds = app.create::<MemDataSet>(None).id();
        app.with_taken_as::<MemDataSet, _>(ds, |_a, d| {
            d.load_from_json(r#"[{"id":1,"n":"Ada"}]"#).unwrap();
            d.core_mut().set_cached_updates(true);
        });
        ccl::db::set_text(&mut app, ds, "n", "Ada L").unwrap();
        // The edit is posted: only posted changes are pending (and sent).
        ccl::db::apply(&mut app, ds, ccl::db::DataOp::Post).unwrap();
        let c = app.create::<RestClient>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<RestClient, _>(c, |app, rc| {
            rc.base_url = url;
            rc.resource = "/users".into();
            rc.async_mode = true;
            rc.data_set = Some(ds);
            let (a, e) = (seen.clone(), seen.clone());
            rc.on_applied
                .add(move |_app, _s, _| a.borrow_mut().push("applied".to_string()));
            rc.on_error
                .add(move |_app, _s, args| e.borrow_mut().push(format!("error {}", args.message)));
            rc.apply_updates(app);
            // A second send while the first runs is refused.
            rc.apply_updates(app);
        });
        // An edit while the request is in flight.
        ccl::db::append_record(&mut app, ds, &[None, Some("Cy".into())]).unwrap();
        release.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && !seen.borrow().iter().any(|l| l.contains("edited while")) {
            app.pump(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            seen.borrow().iter().any(|l| l.contains("in flight")),
            "{:?}",
            seen.borrow()
        );
        assert!(
            seen.borrow().iter().any(|l| l.contains("edited while")),
            "{:?}",
            seen.borrow()
        );
        assert!(!seen.borrow().iter().any(|l| l == "applied"));
        assert!(
            app.with_taken_as::<MemDataSet, _>(ds, |_a, d| d.core().change_count())
                .unwrap()
                > 0
        );
        h.join().unwrap();
    }
}
