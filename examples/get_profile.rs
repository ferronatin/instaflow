use instaflow::InstaFlow;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = InstaFlow::from_env()?;
    println!("{}", api.me().await?.username);
    Ok(())
}
