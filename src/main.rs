use anyhow::Result;
use braid_publisher::sse::BraidMessage;
use optofly_rs::braid_publisher;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    println!("Publisher starting");
    let (tx, mut rx) = tokio::sync::mpsc::channel::<BraidMessage>(64);

    let receiver = tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            continue;
        }
    });

    braid_publisher::run("http://127.0.0.1:8397/events", tx).await?;
    receiver.await?;
    Ok(())
}
