//! Test helper: initializes systems the way Bevy does at start-up, which is
//! when conflicting queries (error B0001) are detected. Catches those crashes
//! in `cargo test` instead of at launch.

use bevy::ecs::schedule::{IntoScheduleConfigs, Schedule, ScheduleLabel};
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::World;

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct Check;

/// Panics if any of the systems has conflicting parameters.
pub fn assert_valid<M>(systems: impl IntoScheduleConfigs<ScheduleSystem, M>) {
    let mut world = World::new();
    let mut schedule = Schedule::new(Check);
    schedule.add_systems(systems);
    schedule
        .initialize(&mut world)
        .expect("schedule should build");
}

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    #[derive(Component)]
    struct Thing;

    /// The same mistake as the start-up crash: two queries on one component,
    /// one of them mutable.
    fn conflicting(_a: Query<&mut Thing>, _b: Query<(), Added<Thing>>) {}

    #[test]
    #[should_panic(expected = "B0001")]
    fn detects_conflicting_queries() {
        super::assert_valid(conflicting);
    }
}
