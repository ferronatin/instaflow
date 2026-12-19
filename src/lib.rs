//! SDK assíncrono para Instagram Login.
use hmac::{Hmac, Mac};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use sha2::Sha256;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("storage unavailable")]
    Storage,
    #[error("queue full")]
    Busy,
    #[error("parâmetro inválido: {0}")]
    Invalid(&'static str),
    #[error("assinatura inválida")]
    Signature,
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("Meta HTTP {status}, código {code}: {message}")]
    Api {
        status: u16,
        code: i64,
        subcode: Option<i64>,
        retry_after: Option<u64>,
        message: String,
    },
}
pub type Result<T> = std::result::Result<T, Error>;
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Clone)]
pub struct Instagram {
    http: Client,
    base: String,
    account: String,
    token: String,
    permits: std::sync::Arc<tokio::sync::Semaphore>,
}
impl Instagram {
    /// Versão no formato vXX.0. Use o ID profissional e o token do Instagram Login.
    pub fn new(version: &str, account: &str, token: &str) -> Result<Self> {
        if !version
            .strip_prefix('v')
            .and_then(|v| v.strip_suffix(".0"))
            .is_some_and(digits)
            || !digits(account)
            || token.trim().is_empty()
        {
            return Err(Error::Invalid("versão, conta ou token"));
        }
        Ok(Self {
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15))
                .build()?,
            base: format!("https://graph.instagram.com/{version}"),
            account: account.into(),
            token: token.into(),
            permits: std::sync::Arc::new(tokio::sync::Semaphore::new(8)),
        })
    }
    async fn call(
        &self,
        id: &str,
        edge: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value> {
        if !digits(id) {
            return Err(Error::Invalid("id"));
        }
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| Error::Invalid("closed"))?;
        let mut retries = 0;
        loop {
            let mut req = self
                .http
                .request(
                    if body.is_some() {
                        Method::POST
                    } else {
                        Method::GET
                    },
                    format!("{}/{}/{}", self.base, id, edge).trim_end_matches('/'),
                )
                .bearer_auth(&self.token)
                .query(query);
            if let Some(b) = &body {
                req = req.json(b)
            }
            let res = req.send().await?;
            let status = res.status();
            let retry_after = res
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok()?.parse::<u64>().ok());
            if body.is_none()
                && (status.as_u16() == 429 || status.is_server_error())
                && retries < 2
                && retry_after.unwrap_or(0) <= 30
            {
                tokio::time::sleep(
                    retry_after
                        .map(Duration::from_secs)
                        .unwrap_or(Duration::from_millis(250 << retries)),
                )
                .await;
                retries += 1;
                continue;
            }
            let bytes = res.bytes().await?;
            let parsed = serde_json::from_slice::<Value>(&bytes);
            if !status.is_success() || parsed.as_ref().is_ok_and(|v| v.get("error").is_some()) {
                let v = parsed.unwrap_or_default();
                let e = &v["error"];
                return Err(Error::Api {
                    status: status.as_u16(),
                    code: e["code"].as_i64().unwrap_or_default(),
                    subcode: e["error_subcode"].as_i64(),
                    retry_after,
                    message: match e["code"].as_i64() {
                        Some(190) => "invalid or expired token",
                        Some(10 | 200) => "permission denied",
                        _ => "request rejected",
                    }
                    .into(),
                });
            }
            return Ok(parsed?);
        }
    }
    async fn page(&self, id: &str, edge: &str, fields: &str, after: Option<&str>) -> Result<Value> {
        let mut q = vec![("fields", fields)];
        if let Some(cursor) = after {
            q.push(("after", cursor))
        }
        self.call(id, edge, &q, None).await
    }
    pub async fn media(&self, after: Option<&str>) -> Result<Value> {
        self.page(&self.account, "media", "id,caption,permalink", after)
            .await
    }
    pub async fn comments(&self, media: &str, after: Option<&str>) -> Result<Value> {
        self.page(media, "comments", "id,text,username,timestamp", after)
            .await
    }
    pub async fn replies(&self, comment: &str, after: Option<&str>) -> Result<Value> {
        self.page(comment, "replies", "id,text,username,timestamp", after)
            .await
    }
    pub async fn reply(&self, comment: &str, text: &str) -> Result<Value> {
        if text.trim().is_empty() {
            return Err(Error::Invalid("texto"));
        }
        self.call(comment, "replies", &[], Some(json!({"message":text})))
            .await
    }
    async fn send(&self, key: &str, id: &str, text: &str) -> Result<Value> {
        if !digits(id) || text.trim().is_empty() {
            return Err(Error::Invalid("destinatário ou texto"));
        }
        self.call(
            &self.account,
            "messages",
            &[],
            Some(json!({"recipient":{(key):id},"message":{"text":text}})),
        )
        .await
    }
    /// Destinatário identificado pelo IGSID da conversa.
    pub async fn dm(&self, igsid: &str, text: &str) -> Result<Value> {
        self.send("id", igsid, text).await
    }
    /// Resposta privada vinculada ao comentário.
    pub async fn private_reply(&self, comment: &str, text: &str) -> Result<Value> {
        self.send("comment_id", comment, text).await
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    Comment,
    Direct,
}
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq, Clone)]
pub struct Event {
    pub kind: Kind,
    pub id: String,
    pub sender: String,
    pub text: String,
    pub media: Option<String>,
    pub timestamp: Option<u64>,
}
impl Event {
    pub fn matches(&self, keyword: &str) -> bool {
        let key = keyword.trim().to_lowercase();
        !key.is_empty()
            && self
                .text
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|w| w.to_lowercase() == key)
    }
}
fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
impl Instagram {
    /// Valida X-Hub-Signature-256 sobre os bytes originais antes de interpretar o JSON.
    pub fn events(&self, secret: &str, signature: &str, body: &[u8]) -> Result<Vec<Event>> {
        if secret.is_empty() {
            return Err(Error::Signature);
        }
        let sig = hex::decode(signature.strip_prefix("sha256=").ok_or(Error::Signature)?)
            .map_err(|_| Error::Signature)?;
        let mut mac =
            Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| Error::Signature)?;
        mac.update(body);
        mac.verify_slice(&sig).map_err(|_| Error::Signature)?;
        let root: Value = serde_json::from_slice(body)?;
        let mut out = vec![];
        if root["object"] != "instagram" {
            return Ok(out);
        }
        for e in items(&root["entry"]).filter(|e| e["id"] == self.account.as_str()) {
            let mut push = |kind,
                            id: &Value,
                            sender: &Value,
                            text: &Value,
                            media: &Value,
                            timestamp: Option<u64>| {
                if let (Some(id), Some(sender), Some(text)) =
                    (id.as_str(), sender.as_str(), text.as_str())
                    && !id.is_empty()
                    && digits(sender)
                    && sender != self.account
                    && !text.trim().is_empty()
                {
                    out.push(Event {
                        kind,
                        timestamp,
                        id: id.into(),
                        sender: sender.into(),
                        text: text.into(),
                        media: media.as_str().map(String::from),
                    })
                }
            };
            for change in items(&e["changes"]).filter(|c| c["field"] == "comments") {
                let v = &change["value"];
                push(
                    Kind::Comment,
                    &v["id"],
                    &v["from"]["id"],
                    &v["text"],
                    &v["media"]["id"],
                    e["time"].as_u64(),
                )
            }
            for m in items(&e["messaging"]) {
                let v = &m["message"];
                if v["is_echo"] != true
                    && v["is_deleted"] != true
                    && m["recipient"]["id"] == self.account.as_str()
                {
                    push(
                        Kind::Direct,
                        &v["mid"],
                        &m["sender"]["id"],
                        &v["text"],
                        &Value::Null,
                        m["timestamp"].as_u64().map(|ms| ms / 1000),
                    )
                }
            }
        }
        Ok(out)
    }
}
pub mod dispatch;
mod sdk;
#[cfg(test)]
mod tests;
pub use sdk::*;
#[cfg(feature = "automation")]
pub mod automation;
pub mod prelude {
    #[cfg(feature = "automation")]
    pub use crate::automation::*;
    pub use crate::dispatch::Dispatcher;
    pub use crate::{Error, Event, InstaFlow, Instagram, Kind, Result};
}

#[cfg(feature = "oauth")]
pub mod oauth;
#[cfg(feature = "automation")]
pub mod storage;
