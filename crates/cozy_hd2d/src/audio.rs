//! Synthesized sound: gameplay SFX drained from the simulation queue and a gentle ambience that
//! follows the area (pastoral chimes outdoors, slower at night, soft music box indoors, low drips
//! in the mine). Mute and volume come from [`UiState`]; nothing plays on the pause screen.

use std::{collections::HashMap, time::Duration};

use bevy::{
    audio::{AudioPlayer, Pitch, PlaybackSettings, Volume},
    prelude::*,
};
use fazendinha_wasm::world::{
    SFX_CHICKEN, SFX_CHOP, SFX_COIN, SFX_COW, SFX_DOOR, SFX_EAT, SFX_ERROR, SFX_HARVEST, SFX_HEART, SFX_HOE, SFX_PICK, SFX_PLANT, SFX_SCYTHE, SFX_SHEEP, SFX_UPGRADE,
    SFX_WATER,
};

use crate::{
    scene::{ActiveScene, LightingKind},
    sim::{Screen, SimResource, UiState},
};

#[derive(Resource)]
pub struct AudioState {
    note_timer: f32,
    step: usize,
    pitches: HashMap<(u32, u64), Handle<Pitch>>,
    /// SFX played since start (for tests and telemetry).
    pub sfx_played: u64,
}

impl Default for AudioState {
    fn default() -> Self {
        Self { note_timer: 1.5, step: 0, pitches: HashMap::new(), sfx_played: 0 }
    }
}

impl AudioState {
    fn pitch(&mut self, assets: &mut Assets<Pitch>, freq: f32, ms: u64) -> Handle<Pitch> {
        self.pitches.entry(((freq * 10.0) as u32, ms)).or_insert_with(|| assets.add(Pitch::new(freq, Duration::from_millis(ms)))).clone()
    }
}

pub fn sfx_tone(sfx: u8) -> (f32, u64) {
    match sfx {
        SFX_HOE => (185.0, 75),
        SFX_WATER => (520.0, 95),
        SFX_PLANT => (440.0, 65),
        SFX_HARVEST => (660.0, 110),
        SFX_SCYTHE => (350.0, 65),
        SFX_CHOP => (155.0, 85),
        SFX_PICK => (295.0, 70),
        SFX_COIN | SFX_UPGRADE => (784.0, 120),
        SFX_HEART => (698.0, 130),
        SFX_COW => (146.0, 180),
        SFX_CHICKEN => (880.0, 70),
        SFX_SHEEP => (262.0, 140),
        SFX_DOOR => (247.0, 90),
        SFX_EAT => (494.0, 95),
        SFX_ERROR => (130.0, 110),
        _ => (392.0, 60),
    }
}

/// (frequency, seconds until the next note, note length in ms)
const DAY: &[(f32, f32, u64)] = &[(523.25, 1.8, 220), (659.25, 1.4, 200), (783.99, 2.2, 260), (659.25, 1.6, 200), (587.33, 1.5, 210), (493.88, 2.6, 250), (392.00, 2.8, 260), (440.00, 1.9, 210)];
const NIGHT: &[(f32, f32, u64)] = &[(392.00, 3.2, 320), (493.88, 2.9, 300), (440.00, 3.6, 340), (329.63, 4.0, 360)];
const INDOOR: &[(f32, f32, u64)] = &[(659.25, 2.0, 180), (783.99, 2.0, 180), (880.00, 2.4, 200), (783.99, 2.2, 180), (698.46, 2.6, 200), (587.33, 3.0, 220)];
const MINE: &[(f32, f32, u64)] = &[(196.00, 3.6, 240), (220.00, 4.4, 220), (174.61, 3.2, 260), (1318.5, 5.0, 40), (164.81, 4.0, 260)];

pub fn update_audio(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimResource>,
    ui: Res<UiState>,
    active: Res<ActiveScene>,
    mut state: ResMut<AudioState>,
    mut pitches: ResMut<Assets<Pitch>>,
) {
    let volume = if ui.muted { 0.0 } else { ui.volume.clamp(0.0, 1.0) };
    // Always drain the queue so sounds never pile up while muted or paused.
    loop {
        let sfx = sim.game.pop_sfx();
        if sfx == 0 {
            break;
        }
        if volume <= 0.0 || ui.screen != Screen::Playing {
            continue;
        }
        let (freq, ms) = sfx_tone(sfx);
        let handle = state.pitch(&mut pitches, freq, ms);
        state.sfx_played += 1;
        commands.spawn((AudioPlayer(handle), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.14 * volume))));
    }
    if volume <= 0.0 || ui.screen == Screen::Paused {
        return;
    }
    state.note_timer -= time.delta_secs();
    if state.note_timer > 0.0 {
        return;
    }
    let m = sim.game.minutes;
    let night = !(360.0..=1140.0).contains(&m);
    let (melody, gain) = match (ui.screen, active.lighting) {
        (Screen::MainMenu, _) => (DAY, 0.035),
        (_, Some(LightingKind::Mine)) => (MINE, 0.030),
        (_, Some(LightingKind::Interior)) => (INDOOR, 0.026),
        _ if night => (NIGHT, 0.030),
        _ => (DAY, 0.035),
    };
    let (freq, wait, ms) = melody[state.step % melody.len()];
    state.step = state.step.wrapping_add(1);
    state.note_timer = wait;
    let handle = state.pitch(&mut pitches, freq, ms);
    commands.spawn((AudioPlayer(handle), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gain * volume))));
}
