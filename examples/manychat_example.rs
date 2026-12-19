use instaflow::prelude::*;
#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let rule = Automation::from_json(&std::fs::read_to_string("examples/catalog.json")?)?;
    #[cfg(feature = "sqlite")]
    let storage: Option<std::sync::Arc<dyn instaflow::storage::Storage>> = Some(
        std::sync::Arc::new(instaflow::storage::SqliteStorage("catalog.db".into())),
    );
    #[cfg(not(feature = "sqlite"))]
    let storage: Option<std::sync::Arc<dyn instaflow::storage::Storage>> = Some(
        std::sync::Arc::new(instaflow::storage::FileStorage("catalog.state".into())),
    );
    let engine = Engine::with_storage(
        InstaFlow::from_env()?,
        std::env::var("IG_APP_SECRET")?,
        std::env::var("IG_VERIFY_TOKEN")?,
        rule,
        storage,
    )
    .await?;
    engine
        .serve(
            tokio::net::TcpListener::bind("127.0.0.1:3000").await?,
            async {
                let _ = tokio::signal::ctrl_c().await;
            },
        )
        .await?;
    Ok(())
}
