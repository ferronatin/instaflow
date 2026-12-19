//! Instagram Login. Keep each pending grant in its initiating browser session.
use super::*;
use reqwest::Url;
use std::time::Instant;
const SCOPES: &str = "instagram_business_basic,instagram_business_manage_comments,instagram_business_manage_messages";
pub struct Login {
    app: String,
    redirect: String,
    state: String,
    created: Instant,
}
pub struct Grant {
    pub user_id: String,
    pub permissions: Vec<String>,
    token: String,
}
#[derive(serde::Deserialize)]
pub struct Token {
    access_token: String,
    pub expires_in: u64,
}
fn http() -> Result<Client> {
    Ok(Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?)
}
async fn exchange(req: reqwest::RequestBuilder) -> Result<Value> {
    let response = req
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| Error::Http(e.without_url()))?;
    response
        .json()
        .await
        .map_err(|e| Error::Http(e.without_url()))
}
impl Login {
    /// Create a single-use login request that expires locally after ten minutes.
    pub fn begin(app: &str, redirect: &str) -> Result<(Self, Url)> {
        let invalid = || Error::Invalid("OAuth configuration");
        let callback = Url::parse(redirect).map_err(|_| invalid())?;
        if !digits(app)
            || callback.scheme() != "https"
            || callback.fragment().is_some()
            || callback.password().is_some()
            || !callback.username().is_empty()
        {
            return Err(invalid());
        }
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| invalid())?;
        let state = hex::encode(bytes);
        let mut url =
            Url::parse("https://www.instagram.com/oauth/authorize").map_err(|_| invalid())?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", app),
            ("redirect_uri", redirect),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("state", &state),
        ]);
        Ok((
            Self {
                app: app.into(),
                redirect: redirect.into(),
                state,
                created: Instant::now(),
            },
            url,
        ))
    }
    pub async fn finish(self, state: &str, code: &str, secret: &str) -> Result<Grant> {
        if self.state != state
            || self.created.elapsed() > Duration::from_secs(600)
            || code.is_empty()
            || secret.is_empty()
        {
            return Err(Error::Invalid("OAuth callback"));
        }
        let v = exchange(
            http()?
                .post("https://api.instagram.com/oauth/access_token")
                .form(&[
                    ("client_id", self.app.as_str()),
                    ("client_secret", secret),
                    ("grant_type", "authorization_code"),
                    ("redirect_uri", &self.redirect),
                    ("code", code),
                ]),
        )
        .await?;
        let row = v.pointer("/data/0").unwrap_or(&v);
        let invalid = || Error::Invalid("OAuth response");
        let user_id = match &row["user_id"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return Err(invalid()),
        };
        if !digits(&user_id) {
            return Err(invalid());
        }
        Ok(Grant {
            user_id,
            permissions: row["permissions"]
                .as_str()
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            token: row["access_token"].as_str().ok_or_else(invalid)?.into(),
        })
    }
}
impl Grant {
    pub fn has_required_scopes(&self) -> bool {
        SCOPES
            .split(',')
            .all(|s| self.permissions.iter().any(|p| p == s))
    }
    pub async fn long_lived(&self, secret: &str) -> Result<Token> {
        Ok(serde_json::from_value(
            exchange(
                http()?
                    .get("https://graph.instagram.com/access_token")
                    .query(&[
                        ("grant_type", "ig_exchange_token"),
                        ("client_secret", secret),
                        ("access_token", self.token.as_str()),
                    ]),
            )
            .await?,
        )?)
    }
}
impl Token {
    /// Explicitly expose the credential for a client or secret manager.
    pub fn expose(&self) -> &str {
        &self.access_token
    }
    /// Caller must supply a valid long-lived token aged at least 24 hours.
    pub async fn refresh(current: &str) -> Result<Self> {
        Ok(serde_json::from_value(
            exchange(
                http()?
                    .get("https://graph.instagram.com/refresh_access_token")
                    .query(&[
                        ("grant_type", "ig_refresh_token"),
                        ("access_token", current),
                    ]),
            )
            .await?,
        )?)
    }
}
#[tokio::test]
async fn reject_state() {
    let (login, url) = Login::begin("123", "https://example.org/callback").unwrap();
    assert!(
        url.query_pairs()
            .any(|(k, v)| k == "state" && v.len() == 64)
    );
    assert!(login.finish("wrong", "code", "secret").await.is_err());
}
