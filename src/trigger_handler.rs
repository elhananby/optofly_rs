use std::{collections::HashMap, ops::Div, time::Instant};

use crate::config::TriggerConfig;
use optofly_rs::braid_publisher::{BraidMessage, TrackingSample};
use std::collections::VecDeque;
use tokio::sync::mpsc;

struct VelocityHistory {
    max_samples: usize,
    samples: VecDeque<(f32, f32)>,
}

impl Default for VelocityHistory {
    fn default() -> Self {
        Self::new(10)
    }
}

impl VelocityHistory {
    fn new(n: usize) -> Self {
        assert!(n > 0, "velocity history must hold at least one sample.");
        Self {
            max_samples: n,
            samples: VecDeque::with_capacity(n),
        }
    }

    fn record(&mut self, xvel: f32, yvel: f32) {
        if self.samples.len() >= self.max_samples {
            self.samples.pop_front();
        }
        self.samples.push_back((xvel, yvel));
    }

    fn mean_speed(&self) -> Option<f32> {
        if self.samples.len() < self.max_samples {
            return None;
        }

        let total_speed = self
            .samples
            .iter()
            .map(|&(xvel, yvel)| xvel.hypot(yvel))
            .sum::<f32>();
        Some(total_speed / self.samples.len() as f32)
    }
}

struct TrackedObject {
    first_seen: Instant,
    was_inside: bool,
    velocity_history: VelocityHistory,
}

type TrackedObjects = HashMap<u32, TrackedObject>;

pub(crate) struct TriggerHandler {
    config: TriggerConfig,
    tracked: TrackedObjects,
    last_trigger: Option<Instant>,
}

impl TriggerHandler {
    pub(crate) fn new(config: TriggerConfig) -> Self {
        Self {
            config,
            tracked: TrackedObjects::new(),
            last_trigger: None,
        }
    }

    pub(crate) async fn run(mut self, mut rx: mpsc::Receiver<BraidMessage>) {
        while let Some(message) = rx.recv().await {
            match message {
                BraidMessage::Birth(sample) => self.handle_birth(&sample),
                BraidMessage::Update(sample) => {
                    if self.handle_update(&sample) {
                        println!("TRIGGER");
                    }
                }
                BraidMessage::Death(id) => self.handle_death(id),
            }
        }
    }

    fn is_inside_zone(&self, sample: &TrackingSample) -> bool {
        let (min_x, max_x) = self.config.x_lim;
        let (min_y, max_y) = self.config.y_lim;
        let (min_z, max_z) = self.config.z_lim;

        (min_x..=max_x).contains(&sample.x)
            && (min_y..=max_y).contains(&sample.y)
            && (min_z..=max_z).contains(&sample.z)
    }

    fn is_heading_toward_center(&self, sample: &TrackingSample) -> bool {
        let heading_deg = sample.yvel.atan2(sample.xvel).to_degrees();
        let toward_center_deg = (-sample.y).atan2(-sample.x).to_degrees();

        let difference_deg = (heading_deg - toward_center_deg + 180.0).rem_euclid(360.0) - 180.0;
        difference_deg.abs() <= self.config.heading_cone_deg
    }

    fn is_speed_in_range(&self, mean_speed: f32) -> bool {
        let (min_speed, max_speed) = self.config.velocity_lim;
        (min_speed..=max_speed).contains(&mean_speed)
    }

    fn handle_birth(&mut self, sample: &TrackingSample) {
        let mut object = TrackedObject {
            first_seen: Instant::now(),
            was_inside: self.is_inside_zone(sample),
            velocity_history: VelocityHistory::default(),
        };

        object.velocity_history.record(sample.xvel, sample.yvel);
        self.tracked.insert(sample.obj_id, object);
    }

    fn handle_update(&mut self, sample: &TrackingSample) -> bool {
        let is_inside = self.is_inside_zone(sample);

        let Some(object) = self.tracked.get_mut(&sample.obj_id) else {
            self.handle_birth(sample);
            return false;
        };

        // Add velocity history
        object.velocity_history.record(sample.xvel, sample.yvel);

        // Check if object was previously not in the zone but now is
        let just_entered = !object.was_inside && is_inside;
        object.was_inside = is_inside;

        if !just_entered {
            return false;
        }

        // Check if enough time passed
        let cooldown_passed = match self.last_trigger {
            None => true,
            Some(last) => last.elapsed().as_secs_f32() >= self.config.cooldown_period,
        };

        if !cooldown_passed {
            return false;
        }

        // Check if the object existed for long enough
        let time_alive =
            object.first_seen.elapsed().as_secs_f32() >= self.config.min_tracking_age_sec;
        if !time_alive {
            return false;
        }

        // Check if the fly has enough speed
        let Some(mean_speed) = object.velocity_history.mean_speed() else {
            return false;
        };

        if !self.is_speed_in_range(mean_speed) {
            return false;
        }

        // Check if fly is heading towards the center
        if !self.is_heading_toward_center(sample) {
            return false;
        }

        self.last_trigger = Some(Instant::now());
        return true;
    }

    fn handle_death(&mut self, obj_id: u32) {
        self.tracked.remove(&obj_id);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn qualifying_samples() -> (TrackingSample, TrackingSample) {
        let birth = TrackingSample {
            obj_id: 42,
            frame: 0,
            x: 0.11,
            y: 0.11,
            z: 0.09,
            xvel: 0.1,
            yvel: 0.1,
            zvel: 0.1,
        };

        let entry = TrackingSample {
            frame: 1,
            x: 0.05,
            y: 0.05,
            z: 0.15,
            xvel: -0.2,
            yvel: -0.2,
            ..birth
        };

        (birth, entry)
    }

    fn handler_with_tracked_fly(birth: &TrackingSample, age: Duration) -> TriggerHandler {
        let trigger_config = TriggerConfig::from_file("configs/trigger_config.toml").unwrap();
        let mut trigger_handler = TriggerHandler::new(trigger_config);

        trigger_handler.handle_birth(birth);

        let object = trigger_handler
            .tracked
            .get_mut(&birth.obj_id)
            .expect("birth should insert the fly");

        object.first_seen = Instant::now() - age;
        trigger_handler
    }

    #[test]
    fn triggers_when_fly_enters_and_passes_all_gates() {
        let (birth, entry) = qualifying_samples();
        let mut trigger_handler = handler_with_tracked_fly(&birth, Duration::from_secs(1));
        assert!(
            trigger_handler.handle_update(&entry),
            "expected the fly to pass every trigger gate."
        );
    }

    #[test]
    fn does_not_trigger_when_fly_enters_heading_away_from_center() {
        let (birth, mut entry) = qualifying_samples();
        let mut trigger_handler = handler_with_tracked_fly(&birth, Duration::from_secs(1));

        entry.xvel = -entry.xvel;
        entry.yvel = -entry.yvel;
        assert!(
            !trigger_handler.handle_update(&entry),
            "a fly heading away from the center should not trigger"
        );
    }

    #[test]
    fn does_not_trigger_when_fly_speed_is_not_in_range() {
        let (birth, mut entry) = qualifying_samples();
        let mut trigger_handler = handler_with_tracked_fly(&birth, Duration::from_secs(1));

        entry.xvel = -0.001;
        entry.yvel = -0.001;
        assert!(
            !trigger_handler.handle_update(&entry),
            "a fly below the minimum speed should not trigger"
        );
    }

    #[test]
    fn does_not_trigger_when_not_alive_long_enough() {
        let (birth, entry) = qualifying_samples();
        let mut trigger_handler = handler_with_tracked_fly(&birth, Duration::ZERO);

        assert!(
            !trigger_handler.handle_update(&entry),
            "a fly that has not existed long enough should not trigger"
        );
    }
}
