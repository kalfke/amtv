//! The local web server: the interface, the lap API and the live WebSocket.

use crate::recorder::Lap;
use crate::{App, now_ms};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

type Shared = State<Arc<App>>;

macro_rules! asset {
    ($path:literal, $mime:literal) => {
        ($path, $mime, include_bytes!(concat!("../ui/", $path)).as_slice())
    };
}
const ASSETS: &[(&str, &str, &[u8])] = &[
    asset!("index.html", "text/html; charset=utf-8"),
    asset!("app.css", "text/css; charset=utf-8"),
    asset!("app.js", "text/javascript; charset=utf-8"),
    asset!("charts.js", "text/javascript; charset=utf-8"),
    asset!("laps.js", "text/javascript; charset=utf-8"),
    asset!("icon.svg", "image/svg+xml"),
    asset!("fonts/squada-one.woff2", "font/woff2"),
    asset!("fonts/geist.woff2", "font/woff2"),
    asset!("fonts/jetbrains-mono.woff2", "font/woff2"),
];

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(|| async { send_asset("index.html") }))
        .route("/{*path}", get(|Path(p): Path<String>| async move { send_asset(&p) }))
        .route("/api/status", get(status))
        .route("/api/laps", get(list).post(import))
        .route("/api/laps/{id}", get(read).delete(remove))
        .route("/api/live", get(live))
        .layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        .with_state(app)
}

fn send_asset(path: &str) -> Response {
    match ASSETS.iter().find(|a| a.0 == path) {
        Some((_, mime, body)) => {
            ([(header::CONTENT_TYPE, *mime), (header::CACHE_CONTROL, "no-cache")], *body).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn failed(e: anyhow::Error) -> Response {
    eprintln!("error: {e:#}");
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response()
}

async fn status(State(app): Shared) -> Response {
    Json(app.status()).into_response()
}

async fn list(State(app): Shared) -> Response {
    Json(app.store.lock().unwrap().laps()).into_response()
}

async fn read(State(app): Shared, Path(id): Path<String>) -> Response {
    let result = app.store.lock().unwrap().read(&id);
    match result {
        Ok(Some(text)) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed(e),
    }
}

async fn remove(State(app): Shared, Path(id): Path<String>) -> Response {
    let result = app.store.lock().unwrap().delete(&id);
    match result {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed(e),
    }
}

/// Adds a lap from a file, for example the lap of a team member.
async fn import(State(app): Shared, Json(mut lap): Json<Lap>) -> Response {
    let ok = lap.channels.is_consistent()
        && lap.channels.len() > 1
        && lap.meta.time > 0.0
        && lap.meta.track_length > 0.0
        && lap.channels.dist.is_sorted()
        && lap.channels.time.is_sorted();
    if !ok {
        return (StatusCode::UNPROCESSABLE_ENTITY, "The file does not contain a complete lap.").into_response();
    }
    lap.meta.imported = true;
    lap.meta.recorded_at = lap.meta.recorded_at.min(now_ms());
    match app.save(lap) {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => failed(e),
    }
}

async fn live(State(app): Shared, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    // A browser lets any website open a local WebSocket. Accept only our own pages.
    let get = |name| headers.get(name).and_then(|v| v.to_str().ok());
    if let Some(origin) = get(header::ORIGIN)
        && origin.split_once("://").map(|o| o.1) != get(header::HOST)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| forward(socket, app))
}

async fn forward(mut socket: WebSocket, app: Arc<App>) {
    let mut events = app.events.subscribe();
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(text) => if socket.send(Message::text(text.to_string())).await.is_err() { return },
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            // The page sends no data. This only detects that the page closed.
            message = socket.recv() => if !matches!(message, Some(Ok(_))) { return },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Store, tests::*};
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tower::ServiceExt;

    struct Server {
        app: Arc<App>,
        _dir: TestDir,
    }

    impl Server {
        fn new() -> Self {
            let dir = TestDir::new();
            Self { app: Arc::new(App::new(Store::open(dir.0.clone()).unwrap(), 5606, false)), _dir: dir }
        }

        async fn call(&self, method: &str, path: &str, kind: &str, body: String) -> (StatusCode, String) {
            let request = Request::builder().method(method).uri(path).header("content-type", kind);
            let reply = router(self.app.clone()).oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
            let status = reply.status();
            let bytes = reply.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&bytes).into_owned())
        }

        async fn get(&self, path: &str) -> (StatusCode, String) {
            self.call("GET", path, "", String::new()).await
        }

        async fn import(&self, lap: &Lap) -> (StatusCode, String) {
            self.call("POST", "/api/laps", "application/json", serde_json::to_string(lap).unwrap()).await
        }
    }

    #[tokio::test]
    async fn sends_all_files_of_the_interface() {
        let s = Server::new();
        for (path, _, body) in ASSETS {
            assert_eq!(s.get(&format!("/{path}")).await.0, StatusCode::OK, "{path}");
            assert!(!body.is_empty(), "{path}");
        }
        assert!(s.get("/").await.1.contains("<title>AM Telemetry</title>"));
        assert_eq!(s.get("/nothing.js").await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn imports_reads_and_deletes_a_lap() {
        let s = Server::new();
        let mut events = s.app.events.subscribe();
        let (status, text) = s.import(&small_lap(1000)).await;
        assert_eq!(status, StatusCode::OK);
        let meta: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((&meta["imported"], &meta["id"]), (&Value::from(true), &Value::from("1000")));
        assert!(events.try_recv().unwrap().contains(r#""type":"lap""#));

        let lap: Lap = serde_json::from_str(&s.get("/api/laps/1000").await.1).unwrap();
        assert_eq!(lap.channels, small_lap(1000).channels);
        assert_eq!(s.call("DELETE", "/api/laps/1000", "", String::new()).await.0, StatusCode::NO_CONTENT);
        assert_eq!(s.call("DELETE", "/api/laps/1000", "", String::new()).await.0, StatusCode::NOT_FOUND);
        assert_eq!(s.get("/api/laps/1000").await.0, StatusCode::NOT_FOUND);
        assert_eq!(s.get("/api/laps").await.1, "[]");
    }

    #[tokio::test]
    async fn rejects_bad_laps() {
        let s = Server::new();
        let edits: [fn(&mut Lap); 4] = [
            |l| l.channels.speed.push(1.0),
            |l| l.channels.dist.reverse(),
            |l| l.channels.clear(),
            |l| l.meta.time = 0.0,
        ];
        for edit in edits {
            let mut lap = small_lap(1);
            edit(&mut lap);
            assert_eq!(s.import(&lap).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        }
        // A different website can send only simple content types without permission.
        let text = serde_json::to_string(&small_lap(1)).unwrap();
        let (status, _) = s.call("POST", "/api/laps", "text/plain", text).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(s.get("/api/laps").await.1, "[]");
    }

    #[tokio::test]
    async fn shows_the_status() {
        let status: Value = serde_json::from_str(&Server::new().get("/api/status").await.1).unwrap();
        assert_eq!((&status["connected"], &status["udp_port"]), (&Value::from(false), &Value::from(5606)));
    }
}
