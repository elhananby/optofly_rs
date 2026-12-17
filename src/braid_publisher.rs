use anyhow::Context;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct BraidEvent {
    pub v: u16,
    pub msg: BraidMessage,
    pub trigger_timestamp: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum BraidMessage {
    Birth(TrackingSample),
    Update(TrackingSample),
    Death(u32),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TrackingSample {
    pub obj_id: u32,
    pub frame: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub xvel: f32,
    pub yvel: f32,
    pub zvel: f32,
}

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
            Err(_) => {
                // For now just skipping any errors in the stream.
                continue;
            }
        };

        // Checking backpressure and timing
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_birth_event_parsing() {
        let birth = r#"{"Birth":{"obj_id":42,"frame":10500,"x":0.124,"y":-0.083,"z":0.312,"xvel":0.45,"yvel":-0.12,"zvel":0.03,"n_cameras":4}}"#;
        assert!(matches!(
            serde_json::from_str(birth).unwrap(),
            BraidMessage::Birth(s) if s.obj_id == 42
        ));
    }

    #[test]
    fn test_update_event_parsing() {
        let update = r#"{"Update":{"obj_id":42,"frame":10501,"x":0.1285,"y":-0.0842,"z":0.3123,"xvel":0.46,"yvel":-0.11,"zvel":0.02,"n_cameras":4}}"#;
        assert!(matches!(
            serde_json::from_str(update).unwrap(),
            BraidMessage::Update(s) if s.obj_id == 42
        ));
    }

    #[test]
    fn test_death_event_parsing() {
        let death = r#"{"Death":42}"#;

        assert!(matches!(
            serde_json::from_str(death).unwrap(),
            BraidMessage::Death(s) if s == 42
        ));
    }

    #[test]
    fn test_reject_other_events() {
        let other = r#"{"connected_cameras":["http://127.0.0.1:3440/","http://127.0.0.1:3441/"]}"#;

        assert!(
            serde_json::from_str::<BraidMessage>(other).is_err(),
            "accepted unknown event: {other}"
        );
    }

    #[test]
    fn decodes_death_from_sse_envelope() {
        let data = r#"{"v":3,"msg":{"Death":42},"synced_frame":10500}"#;

        let event: BraidEvent = serde_json::from_str(data).unwrap();

        assert!(matches!(event.msg, BraidMessage::Death(42)));
    }

    #[test]
    fn decodes_birth_from_sse_envelope() {
        let data = r#"{"v":3,"msg":{"Birth":{"obj_id":1,"frame":0,"x":0.0,"y":0.0,"z":0.165,"xvel":0.1315,"yvel":0.1461,"zvel":0.0}},"latency":0.0,"synced_frame":0,"trigger_timestamp":1797435252.9227002}"#;

        let event: BraidEvent = serde_json::from_str(data).unwrap();

        assert!(matches!(
            event.msg,
            BraidMessage::Birth(sample) if sample.obj_id == 1 && sample.frame == 0
        ));
    }

    #[test]
    fn decodes_update_from_sse_envelope() {
        let data = r#"{"v":3,"msg":{"Update":{"obj_id":5,"frame":2,"x":-0.08493736483881108,"y":-0.031206378360476947,"z":0.15495996206929577,"xvel":0.033997484506873316,"yvel":-0.08925806861994962,"zvel":0.01617203644805363,"P00":1e-06,"P01":0.0,"P02":0.0,"P11":1e-06,"P12":0.0,"P22":1e-06,"P33":0.0001,"P44":0.0001,"P55":0.0001}},"latency":0.00024700164794921875,"synced_frame":2,"trigger_timestamp":1797435252.9427001}"#;

        let event: BraidEvent = serde_json::from_str(data).unwrap();

        assert!(matches!(
            event.msg,
            BraidMessage::Update(sample) if sample.obj_id == 5 && sample.frame == 2
        ));
    }
}
