//! Time of day (Step 10): four presets of sun, sky and ambient light, as the
//! article's dropdown had (Morning, Noon, Golden Hour, Dusk). T cycles them;
//! `--time-of-day` or `&time=` picks one at start. Pure view: nothing here reaches
//! the referee.

use std::str::FromStr;

use bevy::prelude::*;
use leafwing_input_manager::prelude::ActionState;

use crate::UnknownName;
use crate::keyboard::{Action, ReadKeys};
use crate::view::Sun;

// ANCHOR: presets
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub enum TimeOfDay {
    Morning,
    /// The look of Steps 2 to 9.
    #[default]
    Noon,
    GoldenHour,
    Dusk,
}

/// What a time of day sets: where the sun is, its color and strength, the sky, and
/// the light that comes from everywhere.
pub struct Preset {
    /// Elevation above the horizon and azimuth from the lane's axis, degrees. An
    /// azimuth of 0 puts the sun behind the start, 180 behind the finish.
    pub elevation: f32,
    pub azimuth: f32,
    pub sun: Color,
    pub illuminance: f32,
    pub sky: Color,
    pub ambient: Color,
    pub ambient_brightness: f32,
}

impl TimeOfDay {
    pub const ALL: [TimeOfDay; 4] = [
        TimeOfDay::Morning,
        TimeOfDay::Noon,
        TimeOfDay::GoldenHour,
        TimeOfDay::Dusk,
    ];

    pub fn preset(self) -> Preset {
        match self {
            TimeOfDay::Morning => Preset {
                elevation: 22.0,
                azimuth: 30.0,
                sun: Color::srgb(1.0, 0.93, 0.82),
                illuminance: 6_500.0,
                sky: Color::srgb(0.74, 0.82, 0.93),
                ambient: Color::srgb(0.85, 0.9, 1.0),
                ambient_brightness: 450.0,
            },
            // The values `view.rs` used before Step 10, so the default look is kept.
            TimeOfDay::Noon => Preset {
                elevation: 54.2,
                azimuth: 56.3,
                sun: Color::WHITE,
                illuminance: 9_000.0,
                sky: Color::srgb(0.62, 0.78, 0.92),
                ambient: Color::WHITE,
                ambient_brightness: 600.0,
            },
            TimeOfDay::GoldenHour => Preset {
                elevation: 12.0,
                azimuth: 150.0,
                sun: Color::srgb(1.0, 0.72, 0.42),
                illuminance: 5_000.0,
                sky: Color::srgb(0.96, 0.74, 0.52),
                ambient: Color::srgb(1.0, 0.82, 0.66),
                ambient_brightness: 380.0,
            },
            TimeOfDay::Dusk => Preset {
                elevation: 4.0,
                azimuth: 165.0,
                sun: Color::srgb(1.0, 0.48, 0.32),
                illuminance: 1_600.0,
                sky: Color::srgb(0.24, 0.22, 0.38),
                ambient: Color::srgb(0.55, 0.6, 0.95),
                ambient_brightness: 260.0,
            },
        }
    }

    /// The one after this in [`TimeOfDay::ALL`], back to the first after the last.
    fn next(self) -> TimeOfDay {
        match self {
            TimeOfDay::Morning => TimeOfDay::Noon,
            TimeOfDay::Noon => TimeOfDay::GoldenHour,
            TimeOfDay::GoldenHour => TimeOfDay::Dusk,
            TimeOfDay::Dusk => TimeOfDay::Morning,
        }
    }
}

/// `morning`, `noon`, `golden` (or `golden-hour`), `dusk`.
impl FromStr for TimeOfDay {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<TimeOfDay, UnknownName> {
        match name {
            "morning" => Ok(TimeOfDay::Morning),
            "noon" => Ok(TimeOfDay::Noon),
            "golden" | "golden-hour" => Ok(TimeOfDay::GoldenHour),
            "dusk" => Ok(TimeOfDay::Dusk),
            _ => Err(UnknownName::new(name, "morning, noon, golden or dusk")),
        }
    }
}

impl Preset {
    /// The sun's rotation: it shines from `elevation` above the horizon, from the
    /// side of the lane facing the camera so that shadows fall toward the walls.
    pub fn sun_rotation(&self) -> Quat {
        let (elevation, azimuth) =
            (self.elevation.to_radians(), self.azimuth.to_radians());
        let toward_sun = Vec3::new(
            -azimuth.cos() * elevation.cos(),
            elevation.sin(),
            azimuth.sin() * elevation.cos(),
        );
        Transform::default()
            .looking_to(-toward_sun, Vec3::Y)
            .rotation
    }
}
// ANCHOR_END: presets

pub struct SkyPlugin(pub TimeOfDay);

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0)
            .add_systems(PreUpdate, cycle_time.after(ReadKeys))
            .add_systems(Update, apply_time.run_if(resource_changed::<TimeOfDay>));
    }
}

fn cycle_time(actions: Query<&ActionState<Action>>, mut time: ResMut<TimeOfDay>) {
    if let Ok(actions) = actions.single()
        && actions.just_pressed(&Action::TimeOfDay)
    {
        *time = time.next();
    }
}

// ANCHOR: apply
/// Set the sun, the sky and the ambient light from the preset.
fn apply_time(
    time: Res<TimeOfDay>,
    mut sun: Query<(&mut DirectionalLight, &mut Transform), With<Sun>>,
    mut sky: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    let preset = time.preset();
    for (mut light, mut transform) in &mut sun {
        light.color = preset.sun;
        light.illuminance = preset.illuminance;
        transform.rotation = preset.sun_rotation();
    }
    sky.0 = preset.sky;
    ambient.color = preset.ambient;
    ambient.brightness = preset.ambient_brightness;
}
// ANCHOR_END: apply
