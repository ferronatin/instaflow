use instaflow::InstaFlow;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = InstaFlow::from_env()?;
    for post in api.posts(20).await? {
        println!("{}", post.id)
    }
    Ok(())
}
