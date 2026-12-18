use crate::config::OptoTriggerConfig;
use anyhow::{Context, Result};
use tokio_serial::{SerialPortBuilderExt, SerialStream};

pub(crate) struct OptoTrigger {
    port: SerialStream,
    config: OptoTriggerConfig,
}

impl OptoTrigger {
    pub(crate) fn open(device_path: &str, baud_rate: u32, config_path: &str) -> Result<Self> {
        let port = tokio_serial::new(device_path, baud_rate)
            .open_native_async()
            .with_context(|| {
                format!("failed to open opto trigger at {device_path} (baud {baud_rate})")
            })?;

        let config = OptoTriggerConfig::from_file(config_path)
            .with_context(|| format!("failed to load optotrigger config from {config_path}"))?;
        Ok(Self { port, config })
    }

    pub(crate) fn trigger() -> bool {}
}
