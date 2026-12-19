use instaflow::InstaFlow;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = InstaFlow::from_env()?;
    api.dm(&std::env::var("IGSID")?, &std::env::var("TEXT")?)
        .await?;
    Ok(())
}
