use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OptoTriggerConfig {
    pub(crate) color: String,
    pub(crate) intensity: u8,
    pub(crate) duration: u16,
    pub(crate) frequency: u16,
}

impl OptoTriggerConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;

        let config: Self = toml::from_str(&contents)
            .with_context(|| format!("failed to parse TOML in {}", path.display()))?;

        config
            .validate()
            .with_context(|| format!("invalid config in {}", path.display()))?;

        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        // Verify color is valid
        ensure!(
            self.color == "red",
            "Currently only red color LED is supported, got {}",
            self.color
        );

        // Verify duration is within reasonable limits (to avoid overheating the LEDs)
        ensure!(
            self.duration < 10_000 && self.duration > 0,
            "duration must be between 0 and 10_000ms, got {}ms",
            self.duration,
        );

        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TriggerConfig {
    pub(crate) x_lim: (f32, f32),
    pub(crate) y_lim: (f32, f32),
    pub(crate) z_lim: (f32, f32),
    pub(crate) velocity_lim: (f32, f32),
    pub(crate) heading_cone_deg: f32,
    pub(crate) min_tracking_age_sec: f32,
    pub(crate) cooldown_period: f32,
    pub(crate) scale: f32,
}

impl TriggerConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read config file {}", path.display()))?;

        let config: Self = toml::from_str(&contents)
            .with_context(|| format!("failed to parse TOML in {}", path.display()))?;

        config
            .validate()
            .with_context(|| format!("invalid config in {}", path.display()))?;

        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        // Validate low < high and not infinite
        for (name, (low, high)) in [
            ("x_lim", self.x_lim),
            ("y_lim", self.y_lim),
            ("z_lim", self.z_lim),
            ("velocity_lim", self.velocity_lim),
        ] {
            ensure!(
                low.is_finite() && high.is_finite() && low < high,
                "{name} must be finite with min < max, got ({low}, {high})"
            );
        }

        // Verify velocity_lim minimum is above 0
        ensure!(
            self.velocity_lim.0 >= 0.0,
            "velocity_lim min must be >= 0, got {}",
            self.velocity_lim.0
        );

        // Verify heading_cone_deg is within 0--180
        ensure!(
            (0.0..=180.0).contains(&self.heading_cone_deg),
            "heading_cone_deg must be in 0..=180, got {}",
            self.heading_cone_deg
        );

        // Verify min_tracking_age and cooldown_period are finite and above 0
        for (name, val) in [
            ("min_tracking_age_sec", self.min_tracking_age_sec),
            ("cooldown_period", self.cooldown_period),
        ] {
            ensure!(
                val.is_finite() && val >= 0.0,
                "{name} must be finite and >= 0, got {val}"
            );
        }

        // verify the scale is between 0.0 and 1.0
        ensure!(
            self.scale.is_finite() && self.scale >= 0.0 && self.scale <= 1.0,
            "scale must be finite and between 0 and 1, got {}",
            self.scale
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_trigger_config_from_toml_file() {
        let path = "configs/trigger_config.toml";

        let trigger_config = TriggerConfig::from_file(path).unwrap();

        assert_eq!(trigger_config.x_lim, (-0.1, 0.1));
        assert_eq!(trigger_config.y_lim, (-0.1, 0.1));
        assert_eq!(trigger_config.z_lim, (0.1, 0.2));
        assert_eq!(trigger_config.velocity_lim, (0.01, 1.0));
        assert_eq!(trigger_config.heading_cone_deg, 30.0);
        assert_eq!(trigger_config.min_tracking_age_sec, 0.1);
        assert_eq!(trigger_config.cooldown_period, 3.0);
        assert_eq!(trigger_config.scale, 0.8);
    }

    #[test]
    fn rejects_heading_cone_above_180_degrees() {
        let data = include_str!("../configs/trigger_config.toml");
        let mut config: TriggerConfig = toml::from_str::<TriggerConfig>(data).unwrap();
        config.validate().expect("baseline config should be valid");

        config.heading_cone_deg = 181.0;

        let error = config
            .validate()
            .expect_err("181 degrees should be rejected");

        assert!(
            error.to_string().contains("heading_cone_deg"),
            "unexpected validation error: {error}"
        );
    }
}
