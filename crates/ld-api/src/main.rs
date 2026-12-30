use ld_api::{run, ApiConfig};

#[tokio::main]
async fn main() {
    let config = match ApiConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ld-api config error: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = run(config).await {
        eprintln!("ld-api error: {e}");
        std::process::exit(1);
    }
}
