//! A per-prompt event stream. It never submits, cancels or completes a job.
//! All network futures live inside execute(), including when it is cancelled.
use super::progress::{Meter, Signal, Update};
use crate::client::Wire;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{future::pending, time::Duration};
use tokio::{
    net::TcpStream,
    sync::watch,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Error, Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const MAX_FRAME: usize = 2 * 1024 * 1024;
const UI_INTERVAL: Duration = Duration::from_millis(80);

enum Link {
    Open(Box<Socket>),
    Reconnect,
    Unsupported,
}

async fn connect(w: &Wire<'_>, client_id: &str, budget: Duration) -> Link {
    let Ok(builder) = w.get("/ws") else {
        return Link::Unsupported;
    };
    // Use the same prefix, origin and credential policy as /prompt. Only
    // the per-request random client ID goes in the query, never a secret.
    let Ok(http) = builder.query(&[("clientId", client_id)]).build() else {
        return Link::Unsupported;
    };
    let mut url = http.url().clone();
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    if url.set_scheme(scheme).is_err() {
        return Link::Unsupported;
    }
    let Ok(mut req) = url.as_str().into_client_request() else {
        return Link::Unsupported;
    };
    req.headers_mut().extend(http.headers().clone());
    let config = WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(8 * 1024)
        .max_frame_size(Some(MAX_FRAME))
        .max_message_size(Some(MAX_FRAME));
    // connect_async_with_config performs a single handshake and does not
    // follow redirections. The HTTP execution path remains independent.
    match timeout(budget, connect_async_with_config(req, Some(config), true)).await {
        Ok(Ok((socket, _))) => Link::Open(Box::new(socket)),
        Err(_) | Ok(Err(Error::Io(_) | Error::ConnectionClosed)) => Link::Reconnect,
        _ => Link::Unsupported,
    }
}

pub(super) struct Feed {
    client_id: String,
    socket: Link,
    meter: Meter,
}

#[derive(Clone, PartialEq)]
enum Reading {
    Waiting,
    Queued,
    Running,
    Reconnecting,
    Live(Update),
}

impl Reading {
    fn update(&self) -> Update {
        match self {
            Self::Waiting => Update::stage("等待服务结果"),
            Self::Queued => Update::stage("排队中"),
            Self::Running => Update::stage("执行工作流"),
            Self::Reconnecting => Update::stage("重连进度中"),
            Self::Live(value) => value.clone(),
        }
    }
}

fn publish(tx: &watch::Sender<Reading>, update: Reading) {
    tx.send_if_modified(|old| {
        if old == &update {
            return false;
        }
        *old = update;
        true
    });
}

impl Feed {
    pub async fn open(w: &Wire<'_>, client_id: String, prompt: &Value) -> Self {
        // Subscribe before the POST to avoid losing the first step of a
        // short job. Never consume the whole execution budget on discovery.
        let ms = (w.p.timeout_seconds * 100).min(1250);
        let socket = connect(w, &client_id, Duration::from_millis(ms)).await;
        Self {
            client_id,
            socket,
            meter: Meter::new(prompt),
        }
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Return only on a terminal signal for this job. If streaming is
    /// unavailable we keep polling history and use scoped job metadata.
    pub async fn listen(self, w: &Wire<'_>, id: &str) {
        let (tx, rx) = watch::channel(Reading::Waiting);
        if matches!(self.socket, Link::Unsupported) {
            w.note("等待服务结果", None);
        }
        tokio::select! {
            _ = self.receive(w, id, &tx) => (),
            _ = deliver(w, rx) => (),
            _ = queue_state(w, id, &tx) => (),
        }
        w.note("核对任务状态", None);
    }

    async fn receive(mut self, w: &Wire<'_>, id: &str, tx: &watch::Sender<Reading>) {
        let mut retries = 0;
        loop {
            match self.socket {
                Link::Open(mut socket) => {
                    let mut ping_outstanding = false;
                    loop {
                        let message = match timeout(Duration::from_secs(20), socket.next()).await {
                            Ok(Some(Ok(message))) => message,
                            Ok(_) => break,
                            Err(_) if ping_outstanding => break,
                            Err(_) => {
                                let send = socket.send(Message::Ping(Default::default()));
                                if !matches!(
                                    timeout(Duration::from_secs(2), send).await,
                                    Ok(Ok(()))
                                ) {
                                    break;
                                }
                                ping_outstanding = true;
                                continue;
                            }
                        };
                        ping_outstanding = false;
                        // A busy server may broadcast many frames. Give
                        // cancellation, timers and /history a fair turn.
                        tokio::task::yield_now().await;
                        match message {
                            Message::Close(_) => break,
                            Message::Text(data) if data.len() <= 512 * 1024 => {
                                let Ok(event) = serde_json::from_str::<Value>(&data) else {
                                    continue;
                                };
                                match self.meter.decode(id, &event) {
                                    Some(Signal::CheckHistory) => return,
                                    Some(Signal::Progress(update)) => {
                                        retries = 0;
                                        publish(tx, Reading::Live(update));
                                    }
                                    None => (),
                                }
                            }
                            // Preview pixels and metadata never go to the observer.
                            _ => (),
                        }
                    }
                }
                Link::Unsupported => {
                    publish(tx, Reading::Waiting);
                    return pending().await;
                }
                Link::Reconnect => (),
            }
            let Some(ms) = [500, 1500, 4000].get(retries) else {
                publish(tx, Reading::Waiting);
                return pending().await;
            };
            retries += 1;
            publish(tx, Reading::Reconnecting);
            sleep(Duration::from_millis(*ms)).await;
            self.socket = connect(w, &self.client_id, Duration::from_secs(4)).await;
            publish(tx, Reading::Waiting);
        }
    }
}

// A watch channel retains only the newest sample. Slow UI or receipt writes
// cannot build an unbounded queue of preview or progress events.
async fn deliver(w: &Wire<'_>, mut rx: watch::Receiver<Reading>) {
    let mut last = None;
    while rx.changed().await.is_ok() {
        let next = rx.borrow_and_update().update();
        if last.as_ref() != Some(&next) {
            w.note(&next.text, next.percent);
            last = Some(next);
            sleep(UI_INTERVAL).await;
        }
    }
}

/// Use only this job's metadata, never /queue (which includes other users'
/// graphs). Older versions and some proxies do not expose the jobs route.
async fn queue_state(w: &Wire<'_>, id: &str, tx: &watch::Sender<Reading>) {
    sleep(Duration::from_secs(2)).await;
    loop {
        if matches!(
            *tx.borrow(),
            Reading::Waiting | Reading::Queued | Reading::Running
        ) {
            let Ok(query) = w.get(&format!("/api/jobs/{id}")) else {
                return pending().await;
            };
            let status = timeout(Duration::from_secs(4), w.metadata_checked(query)).await;
            match status {
                Ok(Ok(job)) if job["id"].as_str() == Some(id) => {
                    // The socket may have seen a newer stage while this GET ran.
                    if matches!(
                        *tx.borrow(),
                        Reading::Waiting | Reading::Queued | Reading::Running
                    ) {
                        match job["status"].as_str() {
                            Some("pending") => publish(tx, Reading::Queued),
                            Some("in_progress") => publish(tx, Reading::Running),
                            Some("completed" | "failed" | "cancelled" | "canceled") => return,
                            _ => (),
                        }
                    }
                }
                Ok(Err(e)) if matches!(e.status, Some(400..=499)) => return pending().await,
                _ => (),
            }
        }
        sleep(Duration::from_secs(4)).await;
    }
}
