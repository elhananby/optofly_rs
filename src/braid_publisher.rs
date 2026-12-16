use anyhow::Context;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;

pub mod sse;
use sse::{BraidEvent, BraidMessage};

pub async fn run(sse_url: &str, tx: tokio::sync::mpsc::Sender<BraidMessage>) -> anyhow::Result<()> {
    let response = reqwest::Client::new()
        .get(sse_url)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .send()
        .await?
        .error_for_status()?;

    println!("Connected to Braid: {}", response.status());

    let mut stream = response.bytes_stream().eventsource();

    while let Some(event) = stream.next().await {
        let event = event.context("Reading an SSE event from Braid")?;
        let decoded_message = match serde_json::from_str::<BraidEvent>(&event.data) {
            Ok(data) => data,
            Err(e) => {
                // For now just skipping any errors in the stream.
                continue;
            }
        };

        // Checking backpressuse and timing
        let available_slots = tx.capacity();
        let started = std::time::Instant::now();
        tx.send(decoded_message.msg).await?; // send message
        let send_elapsed = started.elapsed();

        if available_slots == 0 {
            eprintln!("Available slots = {}", available_slots);
            eprintln!("Send time = {:?}", send_elapsed);
        }
    }
    Ok(())
}
