use super::*;
use crate::storage::{FileStorage, Storage};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::future::IntoFuture;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex, Notify};
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Automation {
    pub version: u8,
    pub id: String,
    pub enabled: bool,
    pub keywords: Vec<String>,
    pub media: Option<String>,
    pub once_per_user: bool,
    pub cooldown: u64,
    pub actions: Vec<Action>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    PrivateReply { message: String },
    ReplyComment { message: String },
    AddTag { tag: String },
    WaitForReply { field: String, seconds: u64 },
    SendMessage { message: String },
    Handoff,
}
impl Automation {
    pub fn from_json(s: &str) -> Result<Self> {
        let a: Self = serde_json::from_str(s)?;
        a.validate()?;
        Ok(a)
    }
    pub fn validate(&self) -> Result<()> {
        let err = || Error::Invalid("automation");
        if self.version != 1
            || self.id.trim().is_empty()
            || self.actions.is_empty()
            || self.actions.len() > 64
            || self.keywords.is_empty()
            || self
                .keywords
                .iter()
                .any(|k| k.is_empty() || !k.chars().all(|c| c.is_alphanumeric() || c == '_'))
        {
            return Err(err());
        }
        let (mut private, mut inbound) = (false, false);
        for a in &self.actions {
            let text = match a {
                Action::PrivateReply { message } => {
                    if private || inbound {
                        return Err(err());
                    }
                    private = true;
                    message
                }
                Action::ReplyComment { message } => message,
                Action::WaitForReply { field, seconds } => {
                    if !private || *seconds == 0 || *seconds > 2592000 {
                        return Err(err());
                    }
                    inbound = true;
                    field
                }
                Action::SendMessage { message } => {
                    if !inbound {
                        return Err(err());
                    }
                    message
                }
                Action::AddTag { tag } => tag,
                Action::Handoff => continue,
            };
            if text.trim().is_empty() {
                return Err(err());
            }
        }
        Ok(())
    }
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Contact {
    pub tags: HashSet<String>,
    pub fields: HashMap<String, String>,
    pub human: bool,
    #[serde(default)]
    pub in_flight: bool,
    pub opted_out: bool,
    pub last_run: HashMap<String, u64>,
    session: Option<Session>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Session {
    rule: String,
    step: usize,
    expires: u64,
    comment: Event,
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct Snapshot {
    account: String,
    contacts: HashMap<String, Contact>,
    seen: HashMap<String, u64>,
    pending: VecDeque<Event>,
    uncertain: HashSet<String>,
    failed: HashSet<String>,
}
#[derive(Clone)]
pub struct Engine(Arc<Inner>);
struct Inner {
    api: Instagram,
    secret: String,
    verify: String,
    storage: Option<Arc<dyn Storage>>,
    data: Mutex<Snapshot>,
    rule: Automation,
    notify: Notify,
    pub_dispatch: crate::dispatch::Dispatcher,
    worker: Mutex<()>,
}
impl Engine {
    /// Use a separate private state path for each account. None selects memory.
    pub async fn open(
        api: Instagram,
        secret: String,
        verify: String,
        rule: Automation,
        path: Option<PathBuf>,
    ) -> Result<Self> {
        Self::with_storage(
            api,
            secret,
            verify,
            rule,
            path.map(|p| Arc::new(FileStorage(p)) as Arc<dyn Storage>),
        )
        .await
    }
    pub async fn with_storage(
        api: Instagram,
        secret: String,
        verify: String,
        rule: Automation,
        storage: Option<Arc<dyn Storage>>,
    ) -> Result<Self> {
        rule.validate()?;
        if secret.trim().is_empty() || verify.trim().is_empty() {
            return Err(Error::Invalid("webhook credentials"));
        }
        let mut data = Snapshot {
            account: api.account.clone(),
            ..Default::default()
        };
        if let Some(store) = storage.clone()
            && let Some(bytes) = tokio::task::spawn_blocking(move || store.load())
                .await
                .map_err(|_| Error::Storage)?
                .map_err(|_| Error::Storage)?
        {
            data = serde_json::from_slice(&bytes)?;
            if data.account != api.account {
                return Err(Error::Invalid("account mismatch"));
            }
        }
        Ok(Self(Arc::new(Inner {
            api,
            secret,
            verify,
            storage,
            data: Mutex::new(data),
            rule,
            notify: Notify::new(),
            worker: Mutex::new(()),
            pub_dispatch: Default::default(),
        })))
    }
    async fn update<T>(&self, f: impl FnOnce(&mut Snapshot) -> Result<T>) -> Result<T> {
        let mut guard = self.0.data.lock().await;
        let mut state = guard.clone();
        let result = f(&mut state)?;
        if let Some(store) = self.0.storage.clone() {
            let bytes = serde_json::to_vec(&state)?;
            tokio::task::spawn_blocking(move || -> std::io::Result<()> { store.commit(&bytes) })
                .await
                .map_err(|_| Error::Storage)?
                .map_err(|_| Error::Storage)?;
        }
        *guard = state;
        Ok(result)
    }
    pub async fn contact(&self, id: &str) -> Option<Contact> {
        self.0.data.lock().await.contacts.get(id).cloned()
    }
    pub async fn forget(&self, id: &str) -> Result<()> {
        let _guard = self.0.worker.lock().await;
        self.update(|s| {
            s.contacts.remove(id);
            s.pending.retain(|e| e.sender != id);
            Ok(())
        })
        .await
    }
    async fn enqueue(&self, events: Vec<Event>) -> Result<()> {
        self.update(|s| {
            s.seen.retain(|_, t| now().saturating_sub(*t) < 8 * 86400);
            for e in events {
                let key = format!("{:?}:{}", e.kind, e.id);
                if s.seen.insert(key, now()).is_none() {
                    s.pending.push_back(e)
                }
            }
            if s.pending.len() > 512 {
                return Err(Error::Busy);
            }
            Ok(())
        })
        .await?;
        self.0.notify.notify_one();
        Ok(())
    }
    /// Process a single queued event. Outbound operations are never automatically retried.
    pub async fn step(&self) -> Result<bool> {
        let _guard = self.0.worker.lock().await;
        let Some(e) = self.0.data.lock().await.pending.front().cloned() else {
            return Ok(false);
        };
        let key = format!("{:?}:{}", e.kind, e.id);
        let mut contact = self.contact(&e.sender).await.unwrap_or_default();
        let rule = &self.0.rule;
        let mut outbound = vec![];
        let mut save = false;
        if !contact.in_flight && !contact.opted_out && !contact.human && rule.enabled {
            let mut session = contact
                .session
                .take()
                .filter(|s| s.expires >= now() && s.rule == rule.id);
            let fresh = e.timestamp.is_some_and(|t| {
                t <= now() + 60
                    && now().saturating_sub(t)
                        < if e.kind == Kind::Direct {
                            86340
                        } else {
                            604740
                        }
            });
            let mut run = false;
            if e.kind == Kind::Direct && e.text.trim().eq_ignore_ascii_case("stop") {
                contact.opted_out = true;
                session = None;
                save = true;
            } else if fresh
                && e.kind == Kind::Comment
                && session.is_none()
                && rule.keywords.iter().any(|k| e.matches(k))
                && rule
                    .media
                    .as_ref()
                    .is_none_or(|m| Some(m) == e.media.as_ref())
                && contact.last_run.get(&rule.id).is_none_or(|t| {
                    !rule.once_per_user && now().saturating_sub(*t) >= rule.cooldown
                })
            {
                session = Some(Session {
                    rule: rule.id.clone(),
                    step: 0,
                    expires: 0,
                    comment: e.clone(),
                });
                run = true;
            } else if fresh
                && e.kind == Kind::Direct
                && let Some(s) = &mut session
                && let Some(Action::WaitForReply { field, .. }) = rule.actions.get(s.step)
            {
                contact.fields.insert(field.clone(), e.text.clone());
                s.step += 1;
                run = true;
            }
            if run && let Some(mut s) = session.take() {
                save = true;
                contact.last_run.insert(rule.id.clone(), now());
                while let Some(a) = rule.actions.get(s.step) {
                    let render = |m: &str| render(m, &s.comment, &e, &contact);
                    match a {
                        Action::WaitForReply { seconds, .. } => {
                            s.expires = now() + seconds;
                            session = Some(s);
                            break;
                        }
                        Action::AddTag { tag } => {
                            contact.tags.insert(tag.clone());
                        }
                        Action::Handoff => {
                            contact.human = true;
                            break;
                        }
                        Action::PrivateReply { message } => {
                            outbound.push((0, s.comment.id.clone(), render(message)))
                        }
                        Action::ReplyComment { message } => {
                            outbound.push((1, s.comment.id.clone(), render(message)))
                        }
                        Action::SendMessage { message } => {
                            outbound.push((2, e.sender.clone(), render(message)))
                        }
                    }
                    s.step += 1;
                }
            }
            contact.session = session;
        }
        let sending = !outbound.is_empty();
        let notify = !contact.opted_out && !contact.in_flight && !contact.human;
        if sending {
            contact.in_flight = true;
        }
        self.update(|db| {
            db.pending.pop_front();
            if sending {
                db.uncertain.insert(key.clone());
            }
            if save {
                db.contacts.insert(e.sender.clone(), contact);
            }
            Ok(())
        })
        .await?;
        if notify {
            for id in self
                .listeners()
                .dispatch(&self.0.api, Arc::new(e.clone()))
                .await
            {
                eprintln!("Listener {id} failed");
            }
        }
        for (kind, id, text) in outbound {
            let api = &self.0.api;
            let result = match kind {
                0 => api.private_reply(&id, &text).await,
                1 => api.reply(&id, &text).await,
                _ => api.dm(&id, &text).await,
            };
            if let Err(err) = result {
                self.update(|db| {
                    db.failed.insert(key.clone());
                    if let Some(c) = db.contacts.get_mut(&e.sender) {
                        c.human = true;
                    }
                    Ok(())
                })
                .await?;
                eprintln!("InstaFlow delivery requires review: {err}");
                return Ok(true);
            }
        }
        if sending {
            self.update(|db| {
                db.uncertain.remove(&key);
                if let Some(c) = db.contacts.get_mut(&e.sender) {
                    c.in_flight = false;
                }
                Ok(())
            })
            .await?
        }
        Ok(true)
    }
    pub fn listeners(&self) -> crate::dispatch::Dispatcher {
        self.0.pub_dispatch.clone()
    }
    pub fn router(&self) -> Router {
        Router::new()
            .route("/webhooks/instagram", get(challenge).post(receive))
            .route("/health", get(|| async { "ok" }))
            .route(
                "/ready",
                get(|State(app): State<Engine>| async move {
                    if app.0.data.lock().await.pending.len() < 512 {
                        StatusCode::OK
                    } else {
                        StatusCode::SERVICE_UNAVAILABLE
                    }
                }),
            )
            .layer(DefaultBodyLimit::max(1024 * 1024))
            .with_state(self.clone())
    }
    /// Stop accepting requests, then drain all accepted work.
    pub async fn serve(
        &self,
        socket: tokio::net::TcpListener,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<()> {
        let server = axum::serve(socket, self.router())
            .with_graceful_shutdown(shutdown)
            .into_future();
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let serve = async move {
            let r = server.await;
            let _ = tx.send(());
            r.map_err(|_| Error::Invalid("server"))
        };
        let process = async {
            loop {
                let notified = self.0.notify.notified();
                if self.step().await? {
                    continue;
                }
                tokio::select! {_= &mut rx=>break,_=notified=>()}
            }
            while self.step().await? {}
            Ok(())
        };
        tokio::try_join!(serve, process)?;
        Ok(())
    }
}
fn render(m: &str, comment: &Event, e: &Event, c: &Contact) -> String {
    let mut rest = m;
    let mut out = String::new();
    while let Some((prefix, tail)) = rest.split_once("{{") {
        let Some((key, after)) = tail.split_once("}}") else {
            break;
        };
        out.push_str(prefix);
        out.push_str(match key {
            "user_id" => &e.sender,
            "comment" => &comment.text,
            "message" => &e.text,
            "media_id" => comment.media.as_deref().unwrap_or_default(),
            _ => key
                .strip_prefix("custom.")
                .and_then(|k| c.fields.get(k))
                .map(String::as_str)
                .unwrap_or_default(),
        });
        rest = after;
    }
    out + rest
}
async fn challenge(
    State(app): State<Engine>,
    Query(q): Query<HashMap<String, String>>,
) -> std::result::Result<String, StatusCode> {
    if q.get("hub.mode").map(String::as_str) != Some("subscribe")
        || q.get("hub.verify_token") != Some(&app.0.verify)
    {
        return Err(StatusCode::FORBIDDEN);
    }
    q.get("hub.challenge")
        .filter(|v| !v.is_empty())
        .cloned()
        .ok_or(StatusCode::BAD_REQUEST)
}
async fn receive(State(app): State<Engine>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    match app.0.api.events(&app.0.secret, sig, &body) {
        Err(Error::Signature) => StatusCode::FORBIDDEN,
        Err(_) => StatusCode::BAD_REQUEST,
        Ok(events) => match app.enqueue(events).await {
            Ok(()) => StatusCode::OK,
            Err(_) => StatusCode::SERVICE_UNAVAILABLE,
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn ambiguous_send_is_quarantined() {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = Instagram::new("v27.0", "10", "fake").unwrap();
        api.base = format!("http://{}", socket.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(
                socket,
                Router::new().fallback(|| async { StatusCode::BAD_GATEWAY }),
            )
            .await
            .unwrap()
        });
        let app = Engine::open(
            api,
            "secret".into(),
            "verify".into(),
            Automation::from_json(include_str!("../examples/catalog.json")).unwrap(),
            None,
        )
        .await
        .unwrap();
        let event = Event {
            kind: Kind::Comment,
            id: "42".into(),
            text: "quero".into(),
            sender: "20".into(),
            media: None,
            timestamp: Some(now()),
        };
        let (a, b) = tokio::join!(
            app.enqueue(vec![event.clone()]),
            app.enqueue(vec![event.clone()])
        );
        a.unwrap();
        b.unwrap();
        assert!(app.step().await.unwrap());
        app.enqueue(vec![event]).await.unwrap();
        assert!(!app.step().await.unwrap());
        assert!(app.contact("20").await.unwrap().human);
        assert!(app.0.data.lock().await.uncertain.contains("Comment:42"));
        server.abort();
    }
    #[test]
    fn unsafe_flow_rejected() {
        let mut a = Automation::from_json(include_str!("../examples/catalog.json")).unwrap();
        a.actions.reverse();
        assert!(a.validate().is_err());
    }
}
