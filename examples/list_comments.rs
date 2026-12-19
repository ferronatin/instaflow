use instaflow::InstaFlow;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = InstaFlow::from_env()?;
    for row in api.list_comments(&std::env::var("MEDIA_ID")?, 50).await? {
        println!("{}", row.id)
    }
    Ok(())
}
