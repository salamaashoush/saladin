use rmcp::ServiceExt;
use rmcp::transport::stdio;
use saladin_mcp::tools::Seat;

/// Speaks the Model Context Protocol on standard input and output, so nothing
/// else may be printed there.
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let seat = Seat::open();
    seat.clone().serve(stdio()).await?.waiting().await?;
    seat.leave().await;
    Ok(())
}
