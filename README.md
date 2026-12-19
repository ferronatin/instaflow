# InstaFlow

[![CI](https://github.com/ferronatin/instaflow/actions/workflows/ci.yml/badge.svg)](https://github.com/ferronatin/instaflow/actions/workflows/ci.yml) · [Português](README.pt-BR.md) · [MIT](LICENSE)

Rust 2024 SDK for Instagram professional accounts. The first working example turns a keyword in a comment into a private conversation, saves two answers and flags the contact for a person to follow up. Early development, single process.

## Install

Use stable Rust and a local checkout. The package has not been published.

```toml
[dependencies]
instaflow = { git = "https://github.com/ferronatin/instaflow", features = ["full"] }
tokio = { version = "1", features = ["full"] }
```

```rust
use instaflow::prelude::*;

#[tokio::main]
async fn main() -> Result<()> {
    let client = InstaFlow::from_env()?;
    println!("@{}", client.me().await?.username);
    for post in client.posts(10).await? {
        println!("{}", post.id);
    }
    Ok(())
}
```

## Run the catalog bot

1. Create a Meta developer app for Instagram API with Instagram Login. Connect an authorized professional test account. Configure the scopes in the [matrix](COMPATIBILITY.md) and generate a test access token in the app dashboard. For accounts outside your app roles, check review and access requirements.
2. Export the five variables in [.env.example](.env.example) into the process environment. Use the supported API version from your dashboard. The verify token is a separate random secret of your choosing. No dotenv loader is enabled.
3. From the repository root run `cargo run --example get_profile`, then `cargo run --features sqlite --example manychat_example`. Keep the working directory private and writable. Stop with Ctrl+C.
4. Route HTTPS to 127.0.0.1:3000 without changing request bytes. Configure the callback at /webhooks/instagram with the same verify token. Subscribe the app and account to comments and messages. Avoid logging query strings. Test with an authorized account commenting QUERO on a post. Reply twice in Direct.
5. Inspect [the rule](examples/catalog.json). Change its ID when changing steps. Restart to reload. STOP in a Direct opts out during automation. Handoff records a flag only. Review failed sends manually.

## API and operating limits

The core client uses Reqwest/Rustls, eight concurrent requests and 15-second timeouts. Reads retry 429 and 5xx twice with bounded delays. Writes never retry automatically. Check eligibility before calling low-level methods. The rule checks webhook timestamps as a proxy for freshness. Meta determines eligibility. No Live automation.

Default automation adds Axum, signed webhooks, ordered listeners and a bounded 512-event inbox. A single worker runs actions sequentially. Engine::serve drives it. With Engine::router, drive Engine::step separately. Unknown events are ignored. Dedupe entries expire after eight days. Storage is memory with Engine::open and None, or a synced file with a path. The example defaults to catalog.state. The sqlite feature switches it to catalog.db. Never switch stores mid-conversation. One account, one rule and one writer per store. Both durable stores rewrite a full snapshot. Protect contact data at rest and set a retention policy. Engine::forget removes a contact and queued events. Event IDs can remain in delivery records.

The oauth feature provides Login::begin and finish, Grant::long_lived and Token::refresh. Bind the pending Login to a browser session on your server, check granted scopes and keep tokens in a secret manager. Renewal is manual. Full includes sqlite and oauth.

Other examples include list_posts, list_comments (MEDIA_ID), send_message (IGSID and TEXT), private_reply and reply_comment (COMMENT_ID and TEXT). The last three perform real writes.

See [progress](PROGRESS.md), [contributing](CONTRIBUTING.md) and [security](SECURITY.md).
