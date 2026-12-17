mod config;
mod trigger_handler;

use optofly_rs::braid_publisher::{self, BraidMessage};
use tokio::sync::mpsc;

use config::TriggerConfig;
use trigger_handler::TriggerHandler;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let trigger_config = TriggerConfig::from_file("configs/trigger_config.toml")?;
    let handler = TriggerHandler::new(trigger_config);
    let (tx, rx) = mpsc::channel::<BraidMessage>(64);

    println!("Publisher starting");
    let receiver = tokio::spawn(handler.run(rx));

    braid_publisher::run("http://127.0.0.1:8397/events", tx).await?;
    receiver.await?;
    Ok(())
}
