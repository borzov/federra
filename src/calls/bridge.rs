//! A single-use loopback page. Only the authenticated socket receives the widget URL.
use axum::{
    Router,
    extract::ws::{WebSocket, WebSocketUpgrade},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse},
    routing::get,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{net::TcpListener, sync::mpsc};
use uuid::Uuid;

struct Gate {
    host: String,
    origin: String,
    ticket: String,
    spent: AtomicBool,
}

impl Gate {
    fn new(host: String) -> Self {
        Self {
            origin: format!("http://{host}"),
            host,
            ticket: Uuid::new_v4().simple().to_string(),
            spent: AtomicBool::new(false),
        }
    }

    fn accept(&self, headers: &HeaderMap) -> bool {
        headers.get(header::HOST).is_some_and(|h| h == &self.host)
            && headers
                .get(header::ORIGIN)
                .is_some_and(|h| h == &self.origin)
            && headers
                .get(header::SEC_WEBSOCKET_PROTOCOL)
                .is_some_and(|h| h == &self.ticket)
            && !self.spent.swap(true, Ordering::AcqRel)
    }
}

pub(super) struct Bridge {
    listener: TcpListener,
    gate: Arc<Gate>,
}

impl Bridge {
    pub(super) async fn bind() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let gate = Arc::new(Gate::new(listener.local_addr()?.to_string()));
        Ok(Self { listener, gate })
    }

    pub(super) fn origin(&self) -> &str {
        &self.gate.origin
    }

    pub(super) fn url(&self) -> String {
        format!("{}/#{}", self.origin(), self.gate.ticket)
    }

    pub(super) async fn connect(self, widget_origin: String) -> Option<WebSocket> {
        let (tx, mut rx) = mpsc::channel(1);
        let gate = self.gate;
        let policy = format!(
            "default-src 'none'; frame-src {widget_origin}; connect-src ws://{}; script-src 'self'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
            gate.host
        );
        let app = Router::new()
            .route(
                "/",
                get(move || async move {
                    (
                        [
                            (header::CONTENT_SECURITY_POLICY, policy),
                            (header::REFERRER_POLICY, "no-referrer".into()),
                            (header::CACHE_CONTROL, "no-store".into()),
                        ],
                        Html(include_str!("host.html")),
                    )
                }),
            )
            .route(
                "/bridge.js",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "text/javascript")],
                        include_str!("bridge.js"),
                    )
                }),
            )
            .route(
                "/call",
                get(move |headers: HeaderMap, ws: WebSocketUpgrade| async move {
                    if !gate.accept(&headers) {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    ws.protocols([gate.ticket.clone()])
                        .max_message_size(512 * 1024)
                        .on_upgrade(move |socket| async move {
                            let _ = tx.send(socket).await;
                        })
                }),
            );
        tokio::select! {
            _ = axum::serve(self.listener, app).into_future() => None,
            socket = rx.recv() => socket,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_is_bound_to_local_origin_host_and_single_ticket() {
        let gate = Gate::new("127.0.0.1:9012".into());
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:9012".parse().unwrap());
        headers.insert(header::ORIGIN, "https://example.org".parse().unwrap());
        headers.insert(header::SEC_WEBSOCKET_PROTOCOL, gate.ticket.parse().unwrap());
        assert!(!gate.accept(&headers));
        headers.insert(header::ORIGIN, gate.origin.parse().unwrap());
        headers.insert(header::HOST, "other.test".parse().unwrap());
        assert!(!gate.accept(&headers));
        headers.insert(header::HOST, "127.0.0.1:9012".parse().unwrap());
        headers.insert(header::SEC_WEBSOCKET_PROTOCOL, "other".parse().unwrap());
        assert!(!gate.accept(&headers));
        headers.insert(header::SEC_WEBSOCKET_PROTOCOL, gate.ticket.parse().unwrap());
        assert!(gate.accept(&headers));
        assert!(!gate.accept(&headers));
    }
}
