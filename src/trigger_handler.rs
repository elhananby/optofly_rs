use std::{collections::HashMap, time::Instant};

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
                BraidMessage::Birth(sample) => self.handle_birth(&sample, Instant::now()),
                BraidMessage::Update(sample) => {
                    if self.handle_update(&sample, Instant::now()) {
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

    fn handle_birth(&mut self, sample: &TrackingSample, now: Instant) {
        let mut object = TrackedObject {
            first_seen: now,
            was_inside: self.is_inside_zone(sample),
            velocity_history: VelocityHistory::default(),
        };

        object.velocity_history.record(sample.xvel, sample.yvel);
        self.tracked.insert(sample.obj_id, object);
    }

    fn handle_update(&mut self, sample: &TrackingSample, now: Instant) -> bool {
        let is_inside = self.is_inside_zone(sample);

        let Some(object) = self.tracked.get_mut(&sample.obj_id) else {
            self.handle_birth(&sample, now);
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
            Some(last) => now.duration_since(last).as_secs_f32() >= self.config.cooldown_period,
        };

        if !cooldown_passed {
            return false;
        }

        // Check if the object existed for long enough
        let time_alive =
            now.duration_since(object.first_seen).as_secs_f32() >= self.config.min_tracking_age_sec;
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

        self.last_trigger = Some(now);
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

    const SAMPLES: &[(f32, f32)] = &[
        (3.0, 4.0), // Speed: 5
        (6.0, 8.0), // Speed: 10
        (0.0, 0.0), // Speed: 0
    ];

    fn full_history(samples: &[(f32, f32)]) -> VelocityHistory {
        let mut velocity_history = VelocityHistory::new(samples.len());

        for &(xvel, yvel) in samples {
            velocity_history.record(xvel, yvel);
        }

        velocity_history
    }

    #[test]
    fn mean_speed_returns_none_until_window_is_full() {
        let mut velocity_history = VelocityHistory::new(3);
        assert!(velocity_history.mean_speed().is_none());

        for &(xvel, yvel) in &SAMPLES[..2] {
            velocity_history.record(xvel, yvel);
            assert!(velocity_history.mean_speed().is_none());
        }
    }

    #[test]
    fn mean_speed_returns_average_of_sample_speeds() {
        let velocity_history = full_history(SAMPLES);

        assert_eq!(velocity_history.mean_speed(), Some(5.0))
    }

    #[test]
    fn mean_speed_excludes_oldest_sample_when_window_overflows() {
        let mut velocity_history = full_history(SAMPLES);

        velocity_history.record(0.0, 2.0);

        assert_eq!(velocity_history.mean_speed(), Some(4.0))
    }

    const TEST_CONFIG: TriggerConfig = TriggerConfig {
        x_lim: (-0.1, 0.1),
        y_lim: (-0.1, 0.1),
        z_lim: (0.1, 0.2),
        velocity_lim: (0.1, 1.0),
        heading_cone_deg: 30.0,
        min_tracking_age_sec: 1.0,
        cooldown_period: 10.0,
        scale: 1.0,
    };

    const OUTSIDE_SAMPLE: TrackingSample = TrackingSample {
        obj_id: 0,
        frame: 0,
        x: 0.2,
        y: 0.0,
        z: 0.15,
        xvel: -0.3,
        yvel: 0.0,
        zvel: 0.0,
    };

    fn handler_with_approaching_fly(obj_id: u32) -> (TriggerHandler, Instant, TrackingSample) {
        let mut handler = TriggerHandler::new(TEST_CONFIG);
        let mut sample = OUTSIDE_SAMPLE;
        sample.obj_id = obj_id;

        let mut now = Instant::now();
        handler.handle_birth(&sample, now);
        for _ in 0..8 {
            now += Duration::from_secs(1);
            sample.frame += 1;
            assert!(!handler.handle_update(&sample, now));
        }

        (handler, now, sample)
    }

    fn add_approaching_fly(
        handler: &mut TriggerHandler,
        obj_id: u32,
        start: Instant,
    ) -> (Instant, TrackingSample) {
        let mut sample = OUTSIDE_SAMPLE;
        let mut now = start;
        sample.obj_id = obj_id;
        handler.handle_birth(&sample, now);
        for _ in 0..8 {
            now += Duration::from_secs(1);
            sample.frame += 1;
            assert!(!handler.handle_update(&sample, now));
        }

        (now, sample)
    }

    #[test]
    fn triggers_when_fly_enters_zone_and_satisfies_all_conditions() {
        // Arrange
        let (mut handler, mut now, mut sample) = handler_with_approaching_fly(0);

        // Act
        now += Duration::from_secs(1);
        sample.frame += 1;
        sample.x = 0.05;
        let triggered = handler.handle_update(&sample, now);

        // Assert
        assert!(triggered);
    }

    #[test]
    fn does_not_retrigger_while_fly_remains_inside_zone() {
        // Arrange
        let (mut handler, mut now, mut sample) = handler_with_approaching_fly(0);

        // Act
        now += Duration::from_secs(1);
        sample.frame += 1;
        sample.x = 0.05;
        assert!(handler.handle_update(&sample, now));

        now += Duration::from_secs(11);
        sample.frame += 1;
        let triggered = handler.handle_update(&sample, now);
        assert!(!triggered);
    }

    #[test]
    fn does_not_trigger_when_heading_becomes_valid_after_entry() {
        // Arrange
        let (mut handler, mut now, mut sample) = handler_with_approaching_fly(0);

        // Act
        now += Duration::from_secs(1);
        sample.frame += 1;
        sample.x = 0.05;
        sample.xvel = 0.3;
        assert!(!handler.handle_update(&sample, now));

        now += Duration::from_secs(1);
        sample.frame += 1;
        // sample.x = 0.03;
        sample.xvel = -0.3;
        assert!(!handler.handle_update(&sample, now));
    }

    #[test]
    fn does_not_trigger_when_another_fly_enters_during_cooldown() {
        let mut handler = TriggerHandler::new(TEST_CONFIG);

        let start = Instant::now();
        let (mut time_a, mut fly_a) = add_approaching_fly(&mut handler, 0, start);
        let (mut time_b, mut fly_b) = add_approaching_fly(&mut handler, 1, start);

        // Act
        time_a += Duration::from_secs(1);
        fly_a.frame += 1;
        fly_a.x = 0.05;
        assert!(handler.handle_update(&fly_a, time_a));

        time_b += Duration::from_secs(2);
        fly_b.frame += 1;
        fly_b.x = 0.05;
        assert!(!handler.handle_update(&fly_b, time_b));
    }
}
