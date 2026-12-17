use std::{collections::HashMap, time::Instant};

use optofly_rs::braid_publisher::{BraidMessage, TrackingSample};
use tokio::sync::mpsc;

use crate::config::TriggerConfig;

struct TrackedObject {
    first_seen: Instant,
    was_inside: bool,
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
                BraidMessage::Update(sample) => self.handle_update(&sample),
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

    fn handle_birth(&mut self, sample: &TrackingSample) {
        let object = TrackedObject {
            first_seen: Instant::now(),
            was_inside: self.is_inside_zone(&sample),
        };
        self.tracked.insert(sample.obj_id, object);
    }

    fn handle_update(&mut self, sample: &TrackingSample) {
        let is_inside = self.is_inside_zone(sample);

        let Some(object) = self.tracked.get_mut(&sample.obj_id) else {
            self.handle_birth(sample);
            return;
        };

        // Check if object was previously not in the zone but now is
        let just_entered = !object.was_inside && is_inside;
        object.was_inside = is_inside;

        if !just_entered {
            return;
        }

        // Check if enough time passed
        let cooldown_passed = match self.last_trigger {
            None => true,
            Some(last) => last.elapsed().as_secs_f32() >= self.config.cooldown_period,
        };

        if !cooldown_passed {
            return;
        }

        // Check if the object existed for long enough
        let time_alive =
            object.first_seen.elapsed().as_secs_f32() >= self.config.min_tracking_age_sec;
        if !time_alive {
            return;
        }

        // Check if the fly has enough speed
        let speed = sample.xvel.hypot(sample.yvel);
        let (min_speed, max_speed) = self.config.velocity_lim;
        let velocity_in_range = (min_speed..=max_speed).contains(&speed);
        if !velocity_in_range {
            return;
        }

        // Check if fly is heading towards the center
        let heading_deg = sample.yvel.atan2(sample.xvel).to_degrees();
        let toward_center_deg = (-sample.y).atan2(-sample.x).to_degrees();

        let difference_deg = (heading_deg - toward_center_deg + 180.0).rem_euclid(360.0) - 180.0;
        let heading_toward_center = difference_deg.abs() <= self.config.heading_cone_deg;

        if !heading_toward_center {
            return;
        }

        println!("TRIGGER");
        self.last_trigger = Some(Instant::now());
    }

    fn handle_death(&mut self, obj_id: u32) {
        self.tracked.remove(&obj_id);
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_fly_passed_every_gate() {}
}
