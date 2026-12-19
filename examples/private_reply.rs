use instaflow::InstaFlow;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = InstaFlow::from_env()?;
    api.private_reply(&std::env::var("COMMENT_ID")?, &std::env::var("TEXT")?)
        .await?;
    Ok(())
}
