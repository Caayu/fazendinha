//! Cozy Vale Verde HUD & Frame-Time Telemetry (`F3` toggle, `F2` hide HUD, `F4` switch profile).

use std::collections::HashMap;

use bevy::{
    light::DirectionalLightShadowMap,
    prelude::*,
    text::{FontSize, FontSource, GenericFontFamily},
    time::Real,
    ui::RelativeCursorPosition,
};
use fazendinha_wasm::{
    hd2d_sprites::render_item_icon_rgba,
    types::{item_name, HOTBAR_SIZE},
};

use crate::{
    lighting::{build_cascade_config, SunLight},
    materials::{make_pixel_art_image, GraphicsProfile},
    simulation::SimResource,
};

#[derive(Resource)]
pub struct FrameTelemetry {
    pub samples_ms: Vec<f32>,
    pub cursor: usize,
    pub show_overlay: bool,
    pub hud_visible: bool,
}

impl Default for FrameTelemetry {
    fn default() -> Self {
        Self {
            samples_ms: Vec::with_capacity(180),
            cursor: 0,
            show_overlay: false,
            hud_visible: true,
        }
    }
}

impl FrameTelemetry {
    pub fn record(&mut self, dt_secs: f32, elapsed_secs: f32) {
        // Skip initial async shader-pipeline warmup and non-render tab suspension gaps (> 200ms)
        if elapsed_secs < 3.0 || dt_secs <= 0.00005 || dt_secs > 0.20 {
            return;
        }
        let ms = dt_secs * 1000.0;
        if self.samples_ms.len() < 180 {
            self.samples_ms.push(ms);
        } else {
            let idx = self.cursor % 180;
            self.samples_ms[idx] = ms;
            self.cursor = self.cursor.wrapping_add(1);
        }
    }

    /// Computes `(avg_fps, p50_ms, p95_ms, p99_ms)` from real frame-time deltas.
    pub fn summary(&self) -> (f32, f32, f32, f32) {
        if self.samples_ms.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let mut sorted = self.samples_ms.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();
        let mean_ms = sorted.iter().sum::<f32>() / n as f32;
        let fps = if mean_ms > 0.001 {
            1000.0 / mean_ms
        } else {
            0.0
        };
        let p50 = sorted[(n * 50 / 100).min(n - 1)];
        let p95 = sorted[(n * 95 / 100).min(n - 1)];
        let p99 = sorted[(n * 99 / 100).min(n - 1)];
        (fps, p50, p95, p99)
    }
}

#[derive(Resource, Default)]
pub struct IconImageCache {
    pub map: HashMap<(u16, u8), Handle<Image>>,
}

#[derive(Component)]
pub struct HudRoot;

#[derive(Component)]
pub struct TopStatusText;

#[derive(Component)]
pub struct TelemetryText;

#[derive(Component)]
pub struct ToastBanner;

#[derive(Component)]
pub struct ToastBannerText;

#[derive(Component)]
pub struct SelectedItemLabel;

#[derive(Component)]
pub struct HotbarSlotBox {
    pub slot: usize,
}

#[derive(Component)]
pub struct HotbarSlotIcon {
    pub slot: usize,
}

#[derive(Component)]
pub struct HotbarSlotCount {
    pub slot: usize,
}

pub fn hud_font(px: f32) -> TextFont {
    TextFont {
        font: FontSource::List(vec![
            FontSource::Generic(GenericFontFamily::SansSerif),
            FontSource::default(),
        ]),
        font_size: FontSize::Px(px),
        ..Default::default()
    }
}

/// Keeps full Unicode accents on native OS fonts while avoiding missing-glyph boxes on WASM subset fallback.
fn ui_str(s: &str) -> String {
    if !cfg!(target_arch = "wasm32") {
        return s.to_string();
    }
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'Á' | 'À' | 'Â' | 'Ã' => 'A',
            'é' | 'ê' => 'e',
            'É' | 'Ê' => 'E',
            'í' => 'i',
            'Í' => 'I',
            'ó' | 'ô' | 'õ' => 'o',
            'Ó' | 'Ô' | 'Õ' => 'O',
            'ú' => 'u',
            'Ú' => 'U',
            'ç' => 'c',
            'Ç' => 'C',
            '•' | '—' => '-',
            _ if c.is_ascii() => c,
            _ => ' ',
        })
        .collect()
}

pub fn spawn_cozy_hud(commands: &mut Commands, images: &mut Assets<Image>) {
    let transparent_icon = images.add(make_pixel_art_image(16, 16, vec![0u8; 16 * 16 * 4]));

    commands
        .spawn((
            Name::new("CozyHudRoot"),
            HudRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(Val::Px(16.0)),
                ..Default::default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            // Top bar: Left status card + Right controls / telemetry card
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexStart,
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|top| {
                top.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.16, 0.13, 0.10, 0.80)),
                    BorderColor::from(Color::srgba(0.88, 0.76, 0.52, 0.85)),
                    Pickable::IGNORE,
                ))
                .with_children(|card| {
                    card.spawn((
                        TopStatusText,
                        Text::new(ui_str("Fazenda Vale Verde • Primavera Dia 1")),
                        hud_font(15.0),
                        TextColor(Color::srgb(0.99, 0.96, 0.89)),
                    ));
                });

                top.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(10.0)),
                        ..Default::default()
                    },
                    BackgroundColor(Color::srgba(0.12, 0.16, 0.22, 0.76)),
                    BorderColor::from(Color::srgba(0.66, 0.80, 0.96, 0.65)),
                    Pickable::IGNORE,
                ))
                .with_children(|card| {
                    card.spawn((
                        TelemetryText,
                        Text::new(ui_str("F5-F8 Clima Solar • N Dormir • F3 Perf • F4 Perfil")),
                        hud_font(13.0),
                        TextColor(Color::srgb(0.92, 0.96, 1.0)),
                    ));
                });
            });

            // Bottom stack: Toast notification + Active tool label + 10-slot Hotbar
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(6.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|bottom| {
                bottom
                    .spawn((
                        ToastBanner,
                        Node {
                            padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(10.0)),
                            ..Default::default()
                        },
                        BackgroundColor(Color::srgba(0.15, 0.12, 0.09, 0.84)),
                        BorderColor::from(Color::srgba(0.94, 0.80, 0.48, 0.85)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|tb| {
                        tb.spawn((
                            ToastBannerText,
                            Text::new(""),
                            hud_font(14.0),
                            TextColor(Color::srgb(1.0, 0.95, 0.82)),
                        ));
                    });

                bottom
                    .spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            ..Default::default()
                        },
                        BackgroundColor(Color::srgba(0.14, 0.11, 0.08, 0.80)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|pill| {
                        pill.spawn((
                            SelectedItemLabel,
                            Text::new("Enxada"),
                            hud_font(13.5),
                            TextColor(Color::srgb(1.0, 0.97, 0.88)),
                        ));
                    });

                bottom
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(6.0),
                            padding: UiRect::all(Val::Px(7.0)),
                            border: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(14.0)),
                            ..Default::default()
                        },
                        BackgroundColor(Color::srgba(0.16, 0.12, 0.09, 0.84)),
                        BorderColor::from(Color::srgba(0.76, 0.62, 0.42, 0.85)),
                    ))
                    .with_children(|bar| {
                        for slot in 0..HOTBAR_SIZE {
                            let key_lbl = if slot == 9 {
                                "0".to_string()
                            } else {
                                format!("{}", slot + 1)
                            };
                            bar.spawn((
                                HotbarSlotBox { slot },
                                RelativeCursorPosition::default(),
                                Node {
                                    width: Val::Px(48.0),
                                    height: Val::Px(48.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(2.5)),
                                    border_radius: BorderRadius::all(Val::Px(9.0)),
                                    ..Default::default()
                                },
                                BackgroundColor(Color::srgba(0.24, 0.19, 0.14, 0.92)),
                                BorderColor::from(Color::srgba(0.52, 0.42, 0.30, 0.85)),
                            ))
                            .with_children(|cell| {
                                cell.spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        top: Val::Px(2.0),
                                        left: Val::Px(4.0),
                                        ..Default::default()
                                    },
                                    Text::new(key_lbl),
                                    TextFont {
                                        font_size: FontSize::Px(10.0),
                                        ..Default::default()
                                    },
                                    TextColor(Color::srgba(0.90, 0.84, 0.72, 0.85)),
                                    Pickable::IGNORE,
                                ));

                                cell.spawn((
                                    HotbarSlotIcon { slot },
                                    ImageNode::new(transparent_icon.clone()),
                                    Node {
                                        width: Val::Px(32.0),
                                        height: Val::Px(32.0),
                                        ..Default::default()
                                    },
                                    Pickable::IGNORE,
                                ));

                                cell.spawn((
                                    HotbarSlotCount { slot },
                                    Node {
                                        position_type: PositionType::Absolute,
                                        bottom: Val::Px(2.0),
                                        right: Val::Px(4.0),
                                        ..Default::default()
                                    },
                                    Text::new(""),
                                    TextFont {
                                        font_size: FontSize::Px(11.0),
                                        ..Default::default()
                                    },
                                    TextColor(Color::srgb(1.0, 0.96, 0.84)),
                                    Pickable::IGNORE,
                                ));
                            });
                        }
                    });
            });
        });
}

/// System 1: Records real frame deltas, handles HUD/Profile hotkeys (`F2`, `F3`, `F4`), and updates hotbar slot clicks.
pub fn update_hud_controls(
    real_time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut telemetry: ResMut<FrameTelemetry>,
    mut profile: ResMut<GraphicsProfile>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut sun_q: Query<&mut bevy::light::CascadeShadowConfig, With<SunLight>>,
    mut sim: ResMut<SimResource>,
    mut hud_q: Query<&mut Visibility, With<HudRoot>>,
    mut slot_box_q: Query<(
        &HotbarSlotBox,
        &RelativeCursorPosition,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    telemetry.record(real_time.delta_secs(), real_time.elapsed_secs());

    if keys.just_pressed(KeyCode::F2) {
        telemetry.hud_visible = !telemetry.hud_visible;
    }
    if keys.just_pressed(KeyCode::F3) {
        telemetry.show_overlay = !telemetry.show_overlay;
        telemetry.samples_ms.clear();
        telemetry.cursor = 0;
    }
    if keys.just_pressed(KeyCode::F4) {
        *profile = match *profile {
            GraphicsProfile::Desktop => GraphicsProfile::Web,
            GraphicsProfile::Web => GraphicsProfile::Desktop,
        };
        shadow_map.size = profile.shadow_map_size();
        if let Ok(mut cascades) = sun_q.single_mut() {
            *cascades = build_cascade_config(*profile);
        }
        sim.game.show_toast(&format!(
            "Perfil gráfico alterado para: {} (sombras {}px)",
            profile.label(),
            profile.shadow_map_size()
        ));
    }

    if let Ok(mut vis) = hud_q.single_mut() {
        *vis = if telemetry.hud_visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    for (hb, rel, mut bg, mut border) in &mut slot_box_q {
        if rel.cursor_over() && mouse.just_pressed(MouseButton::Left) {
            sim.game.selected_slot = hb.slot;
        }
        let selected = hb.slot == sim.game.selected_slot;
        if selected {
            *bg = BackgroundColor(Color::srgba(0.42, 0.31, 0.18, 0.96));
            *border = BorderColor::from(Color::srgb(1.0, 0.86, 0.38));
        } else if rel.cursor_over() {
            *bg = BackgroundColor(Color::srgba(0.30, 0.24, 0.17, 0.94));
            *border = BorderColor::from(Color::srgba(0.76, 0.64, 0.46, 0.90));
        } else {
            *bg = BackgroundColor(Color::srgba(0.22, 0.17, 0.12, 0.90));
            *border = BorderColor::from(Color::srgba(0.48, 0.38, 0.28, 0.85));
        }
    }
}

/// System 2: Updates status text, telemetry overlay, toast banner, and nearest-neighbor hotbar icons.
pub fn update_hud_widgets(
    telemetry: Res<FrameTelemetry>,
    profile: Res<GraphicsProfile>,
    sim: Res<SimResource>,
    mut icon_cache: ResMut<IconImageCache>,
    mut images: ResMut<Assets<Image>>,
    mut status_q: Query<&mut Text, With<TopStatusText>>,
    mut telem_q: Query<&mut Text, (With<TelemetryText>, Without<TopStatusText>)>,
    mut toast_vis_q: Query<&mut Visibility, With<ToastBanner>>,
    mut toast_txt_q: Query<
        &mut Text,
        (
            With<ToastBannerText>,
            Without<TopStatusText>,
            Without<TelemetryText>,
        ),
    >,
    mut item_lbl_q: Query<
        &mut Text,
        (
            With<SelectedItemLabel>,
            Without<TopStatusText>,
            Without<TelemetryText>,
            Without<ToastBannerText>,
        ),
    >,
    mut slot_icon_q: Query<(&HotbarSlotIcon, &mut ImageNode)>,
    mut slot_cnt_q: Query<
        (&HotbarSlotCount, &mut Text),
        (
            Without<TopStatusText>,
            Without<TelemetryText>,
            Without<ToastBannerText>,
            Without<SelectedItemLabel>,
        ),
    >,
) {
    let game = &sim.game;
    let total_mins = (game.minutes as u32) % 1440;
    let hh = total_mins / 60;
    let mm = total_mins % 60;

    if let Ok(mut txt) = status_q.single_mut() {
        txt.0 = ui_str(&format!(
            "Fazenda Vale Verde  •  {} Dia {}  •  {:02}:{:02}\nOuro: {} G   |   Energia: {}/{}   |   Regador: {}/{}",
            game.season.name(),
            game.day,
            hh,
            mm,
            game.gold,
            game.energy,
            game.max_energy,
            game.water_charges,
            game.max_water
        ));
    }

    if let Ok(mut ttxt) = telem_q.single_mut() {
        if telemetry.show_overlay {
            let (fps, p50, p95, p99) = telemetry.summary();
            ttxt.0 = ui_str(&format!(
                "Perfil: {} [F4]  •  {:.1} FPS\nFrame time: P50 {:.2}ms | P95 {:.2}ms | P99 {:.2}ms\nF5 Amanhecer • F6 Meio-Dia • F7 Entardecer • F8 Noite • N Dormir",
                profile.label(),
                fps,
                p50,
                p95,
                p99
            ));
        } else {
            ttxt.0 = ui_str(&format!(
                "WASD Andar • Clique Esq Ferramenta • E/Dir Colher/Porta • N Dormir\nF5-F8 Luz Solar • F3 Métricas ({}) • F2 Ocultar HUD",
                profile.label()
            ));
        }
    }

    if let Ok(mut tvis) = toast_vis_q.single_mut() {
        if telemetry.hud_visible && game.toast_timer > 0.0 && !game.toast_text.is_empty() {
            *tvis = Visibility::Visible;
            if let Ok(mut t_text) = toast_txt_q.single_mut() {
                t_text.0 = ui_str(&game.toast_text);
            }
        } else {
            *tvis = Visibility::Hidden;
        }
    }

    let active_slot = game.inv[game.selected_slot];
    if let Ok(mut lbl) = item_lbl_q.single_mut() {
        if active_slot.item == 0 || active_slot.count == 0 {
            lbl.0 = ui_str("Mãos livres (Clique Direito / E para colher)");
        } else {
            lbl.0 = ui_str(&format!(
                "{}  (Alvo: {}, {})",
                item_name(active_slot.item),
                game.hover_tx,
                game.hover_ty
            ));
        }
    }

    for (icon_comp, mut img_node) in &mut slot_icon_q {
        let inv_entry = game.inv[icon_comp.slot];
        let item = if inv_entry.count > 0 {
            inv_entry.item
        } else {
            0
        };
        let tier = if (1..=5).contains(&item) {
            game.tool_levels[(item - 1) as usize]
        } else {
            1
        };
        let handle = icon_cache
            .map
            .entry((item, tier))
            .or_insert_with(|| {
                let bytes = if item == 0 {
                    vec![0u8; 16 * 16 * 4]
                } else {
                    render_item_icon_rgba(item, tier).to_vec()
                };
                images.add(make_pixel_art_image(16, 16, bytes))
            })
            .clone();
        img_node.image = handle;
    }

    for (cnt_comp, mut c_txt) in &mut slot_cnt_q {
        let inv_entry = game.inv[cnt_comp.slot];
        if inv_entry.item >= 10 && inv_entry.count > 1 {
            c_txt.0 = format!("{}", inv_entry.count);
        } else {
            c_txt.0.clear();
        }
    }
}
