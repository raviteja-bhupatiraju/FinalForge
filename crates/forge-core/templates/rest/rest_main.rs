//! Serves the API of src/lib.rs (ADDR sets the address).

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = std::env::var("ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("Listening on http://{addr} (try http://{addr}/todos)");
    axum::serve(listener, $ID::app()).await
}
