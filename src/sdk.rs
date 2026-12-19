use super::*;
use serde::Deserialize;
/// Shared HTTP pool for one professional account.
pub type InstaFlow = Instagram;
#[derive(Default)]
pub struct Builder {
    version: String,
    account: String,
    token: String,
}
impl Builder {
    pub fn version(mut self, v: impl Into<String>) -> Self {
        self.version = v.into();
        self
    }
    pub fn account_id(mut self, v: impl Into<String>) -> Self {
        self.account = v.into();
        self
    }
    pub fn access_token(mut self, v: impl Into<String>) -> Self {
        self.token = v.into();
        self
    }
    pub fn build(self) -> Result<Instagram> {
        Instagram::new(&self.version, &self.account, &self.token)
    }
}
#[derive(Debug, Deserialize)]
pub struct Profile {
    pub id: String,
    pub username: String,
    pub biography: Option<String>,
    pub followers_count: Option<u64>,
    pub media_count: Option<u64>,
}
#[derive(Debug, Deserialize)]
pub struct Post {
    pub id: String,
    pub caption: Option<String>,
    pub permalink: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct Comment {
    pub id: String,
    pub text: Option<String>,
    pub username: Option<String>,
    pub timestamp: Option<String>,
}
impl Instagram {
    pub fn builder() -> Builder {
        Builder::default()
    }
    pub fn from_env() -> Result<Self> {
        let read = |key| std::env::var(key).map_err(|_| Error::Invalid(key));
        Self::new(
            &read("IG_VERSION")?,
            &read("IG_ACCOUNT_ID")?,
            &read("IG_TOKEN")?,
        )
    }
    pub async fn me(&self) -> Result<Profile> {
        Ok(serde_json::from_value(
            self.call(
                &self.account,
                "",
                &[(
                    "fields",
                    "id,username,biography,followers_count,media_count",
                )],
                None,
            )
            .await?,
        )?)
    }
    async fn collect_pages<T: serde::de::DeserializeOwned>(
        &self,
        id: &str,
        edge: &str,
        fields: &str,
        limit: usize,
    ) -> Result<Vec<T>> {
        let mut out = Vec::new();
        let mut cursor = None::<String>;
        let mut seen = std::collections::HashSet::new();
        while out.len() < limit {
            let page = self.page(id, edge, fields, cursor.as_deref()).await?;
            let rows: Vec<T> = serde_json::from_value(page["data"].clone())?;
            out.extend(rows.into_iter().take(limit - out.len()));
            if !page["paging"]["next"].is_string() || out.len() == limit {
                break;
            }
            let next = page["paging"]["cursors"]["after"]
                .as_str()
                .ok_or(Error::Invalid("cursor"))?;
            if !seen.insert(next.to_owned()) || seen.len() > 1000 {
                return Err(Error::Invalid("pagination loop"));
            }
            cursor = Some(next.to_owned());
        }
        Ok(out)
    }
    pub async fn posts(&self, limit: usize) -> Result<Vec<Post>> {
        self.collect_pages(&self.account, "media", "id,caption,permalink", limit)
            .await
    }
    pub async fn list_comments(&self, id: &str, limit: usize) -> Result<Vec<Comment>> {
        self.collect_pages(id, "comments", "id,text,username,timestamp", limit)
            .await
    }
}
