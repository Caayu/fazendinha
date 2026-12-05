//! In-game HUD: status card, energy/water bars, toolbar, hotbar, context hint, toast, fishing
//! minigame and the optional frame-time overlay (F3). F2 hides the HUD for screenshots.

use bevy::{ecs::hierarchy::ChildSpawnerCommands, prelude::*, ui::RelativeCursorPosition};
use fazendinha_wasm::{
    cooking::{BUFF_FISHING, BUFF_HARVEST, BUFF_MINING, BUFF_SPEED, BUFF_VIGOR},
    mine::mine_biome,
    progression::{SKILL_COUNT, SKILL_NAMES},
    types::{item_desc, item_name, FishingMode, MapId, Season, Weather, HOTBAR_SIZE, ITEM_FISH_BASE},
};

use super::{button_with, clean, image, item_tier, row, Action, BtnKind, FrameTelemetry, Glyph, UiBlocker, UiButton, UiFonts, UiIcons, HUD_BG, HUD_LINE, HUD_SOFT, HUD_TEXT, INK, LAYER_HUD};
use crate::{
    persistence::SaveStore,
    sim::{DevMode, Panel, Screen, SimResource, UiState},
};

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudText {
    Farm,
    Map,
    Date,
    Weather,
    Time,
    Gold,
    Energy,
    Water,
    Skills,
    Buff,
    Mine,
    Toast,
    Hint,
    ItemLabel,
    Mute,
    Perf,
    Count(usize),
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudVis {
    Root,
    Toast,
    Hint,
    Perf,
    Dev,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudImg {
    Season,
    Weather,
    Slot(usize),
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum HudFill {
    Energy,
    Water,
}

#[derive(Component)]
pub struct FishWidget;
#[derive(Component)]
pub struct FishBar;
#[derive(Component)]
pub struct FishIcon;
#[derive(Component)]
pub struct FishTreasure;
#[derive(Component)]
pub struct FishProgress;

fn txt(p: &mut ChildSpawnerCommands, fonts: &UiFonts, px: f32, bold: bool, color: Color, marker: HudText) {
    p.spawn((Text::new(""), fonts.font(px, bold), TextColor(color), marker, Pickable::IGNORE));
}

fn bar(parent: &mut ChildSpawnerCommands, fonts: &UiFonts, icon: Handle<Image>, fill_color: Color, fill: HudFill, label: HudText) {
    parent.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
        image(r, icon, 16.0);
        r.spawn((
            Node { width: Val::Px(150.0), height: Val::Px(11.0), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(6.0)), overflow: Overflow::clip(), ..Default::default() },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.35)),
            BorderColor::all(Color::srgba(1.0, 0.95, 0.8, 0.35)),
            Pickable::IGNORE,
        ))
        .with_children(|t| {
            t.spawn((Node { width: Val::Percent(100.0), height: Val::Percent(100.0), border_radius: BorderRadius::all(Val::Px(6.0)), ..Default::default() }, BackgroundColor(fill_color), fill, Pickable::IGNORE));
        });
        txt(r, fonts, 13.0, true, HUD_TEXT, label);
    });
}

fn glyph_node(icons: &UiIcons, g: Glyph, marker: HudImg) -> impl Bundle {
    (ImageNode::new(icons.glyph(g)), Node { width: Val::Px(16.0), height: Val::Px(16.0), flex_shrink: 0.0, ..Default::default() }, marker, Pickable::IGNORE)
}

pub fn spawn_hud(commands: &mut Commands, fonts: &UiFonts, icons: &UiIcons) {
    commands
        .spawn((
            Name::new("HudRoot"),
            HudVis::Root,
            Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..Default::default() },
            GlobalZIndex(10),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            // Status card (top-left).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(14.0),
                    top: Val::Px(14.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    ..Default::default()
                },
                BackgroundColor(HUD_BG),
                BorderColor::all(HUD_LINE),
                UiBlocker(LAYER_HUD),
                RelativeCursorPosition::default(),
            ))
            .with_children(|c| {
                txt(c, fonts, 17.0, true, Color::srgb(1.0, 0.90, 0.62), HudText::Farm);
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    image(r, icons.glyph(Glyph::Pin), 15.0);
                    txt(r, fonts, 14.0, true, HUD_TEXT, HudText::Map);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    r.spawn(glyph_node(icons, Glyph::Spring, HudImg::Season));
                    txt(r, fonts, 14.0, false, HUD_TEXT, HudText::Date);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    r.spawn(glyph_node(icons, Glyph::Sun, HudImg::Weather));
                    txt(r, fonts, 14.0, false, HUD_TEXT, HudText::Weather);
                    image(r, icons.glyph(Glyph::Clock), 15.0);
                    txt(r, fonts, 15.0, true, HUD_TEXT, HudText::Time);
                });
                c.spawn((row(6.0), Pickable::IGNORE)).with_children(|r| {
                    image(r, icons.glyph(Glyph::Coin), 16.0);
                    txt(r, fonts, 15.0, true, Color::srgb(1.0, 0.86, 0.36), HudText::Gold);
                });
                bar(c, fonts, icons.glyph(Glyph::Bolt), Color::srgb(0.98, 0.78, 0.25), HudFill::Energy, HudText::Energy);
                bar(c, fonts, icons.glyph(Glyph::Drop), Color::srgb(0.32, 0.66, 0.95), HudFill::Water, HudText::Water);
                txt(c, fonts, 12.0, false, HUD_SOFT, HudText::Skills);
                c.spawn((Text::new(""), fonts.font(13.0, true), TextColor(Color::srgb(0.70, 0.95, 0.62)), HudText::Buff, Node { display: Display::None, ..Default::default() }, Pickable::IGNORE));
                c.spawn((Text::new(""), fonts.font(13.0, true), TextColor(Color::srgb(0.80, 0.86, 1.0)), HudText::Mine, Node { display: Display::None, max_width: Val::Px(320.0), ..Default::default() }, Pickable::IGNORE));
            });

            // Toolbar (top-right).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(14.0),
                    top: Val::Px(14.0),
                    // One row on 16:9 windows; wraps only on narrow ones.
                    max_width: Val::Percent(72.0),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::FlexEnd,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(6.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|t| {
                for (label, panel) in [
                    ("Mochila  I", Panel::Bag),
                    ("Habilidades  H", Panel::Skills),
                    ("Decorar  B", Panel::Decor),
                    ("Cozinha  C", Panel::Kitchen),
                    ("Moradores  R", Panel::Residents),
                    ("Mapa  M", Panel::Atlas),
                    ("Mina  G", Panel::MineLift),
                ] {
                    button_with(t, fonts, label, None, Action::TogglePanel(panel), BtnKind::Hud, true, LAYER_HUD, 13.0);
                }
                let mute = button_with(t, fonts, "", None, Action::ToggleMute, BtnKind::Hud, true, LAYER_HUD, 13.0);
                t.commands().entity(mute).with_children(|b| {
                    txt(b, fonts, 13.0, true, HUD_TEXT, HudText::Mute);
                });
                button_with(t, fonts, "Salvar", None, Action::SaveNow, BtnKind::Hud, true, LAYER_HUD, 13.0);
                button_with(t, fonts, "Menu  Esc", None, Action::OpenPause, BtnKind::Hud, true, LAYER_HUD, 13.0);
            });

            // Toast (top-center).
            root.spawn((
                // Below the toolbar (even when it wraps to two rows) so it never covers a button.
                Node { position_type: PositionType::Absolute, top: Val::Px(104.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..Default::default() },
                HudVis::Toast,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|w| {
                w.spawn((
                    Node { max_width: Val::Px(560.0), padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(14.0)), ..Default::default() },
                    BackgroundColor(Color::srgba(0.99, 0.95, 0.84, 0.96)),
                    BorderColor::all(Color::srgb(0.62, 0.44, 0.26)),
                    Pickable::IGNORE,
                ))
                .with_children(|b| {
                    b.spawn((Text::new(""), fonts.font(15.0, true), TextColor(INK), TextLayout::new(Justify::Center, LineBreak::WordBoundary), HudText::Toast, Pickable::IGNORE));
                });
            });

            // Bottom: hint, item label and hotbar.
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(6.0),
                    ..Default::default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|b| {
                b.spawn((
                    Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..Default::default() },
                    BackgroundColor(Color::srgba(0.12, 0.16, 0.12, 0.80)),
                    HudVis::Hint,
                    Visibility::Hidden,
                    Pickable::IGNORE,
                ))
                .with_children(|h| txt(h, fonts, 14.0, true, Color::srgb(0.92, 1.0, 0.86), HudText::Hint));
                b.spawn((
                    Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)), border_radius: BorderRadius::all(Val::Px(9.0)), max_width: Val::Px(720.0), ..Default::default() },
                    BackgroundColor(HUD_BG),
                    Pickable::IGNORE,
                ))
                .with_children(|h| {
                    h.spawn((Text::new(""), fonts.font(13.0, false), TextColor(HUD_TEXT), TextLayout::new(Justify::Center, LineBreak::WordBoundary), HudText::ItemLabel, Pickable::IGNORE));
                });
                b.spawn((
                    Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(5.0), padding: UiRect::all(Val::Px(6.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(14.0)), ..Default::default() },
                    BackgroundColor(Color::srgba(0.13, 0.11, 0.08, 0.80)),
                    BorderColor::all(HUD_LINE),
                    UiBlocker(LAYER_HUD),
                    RelativeCursorPosition::default(),
                ))
                .with_children(|bar| {
                    for slot in 0..HOTBAR_SIZE {
                        bar.spawn((
                            Node {
                                width: Val::Px(54.0),
                                height: Val::Px(54.0),
                                border: UiRect::all(Val::Px(2.0)),
                                border_radius: BorderRadius::all(Val::Px(9.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..Default::default()
                            },
                            BackgroundColor(BtnKind::Slot.colors(true).0),
                            BorderColor::all(HUD_LINE),
                            RelativeCursorPosition::default(),
                            UiButton { action: Action::SelectSlot(slot), layer: LAYER_HUD, enabled: true, kind: BtnKind::Slot },
                        ))
                        .with_children(|s| {
                            s.spawn((ImageNode::default(), Node { width: Val::Px(38.0), height: Val::Px(38.0), ..Default::default() }, HudImg::Slot(slot), Visibility::Hidden, Pickable::IGNORE));
                            s.spawn((
                                Text::new(if slot == 9 { "0".to_string() } else { (slot + 1).to_string() }),
                                fonts.font(11.0, true),
                                TextColor(HUD_SOFT),
                                Node { position_type: PositionType::Absolute, left: Val::Px(4.0), top: Val::Px(1.0), ..Default::default() },
                                Pickable::IGNORE,
                            ));
                            s.spawn((
                                Text::new(""),
                                fonts.font(13.0, true),
                                TextColor(Color::WHITE),
                                Node { position_type: PositionType::Absolute, right: Val::Px(4.0), bottom: Val::Px(1.0), ..Default::default() },
                                HudText::Count(slot),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            });

            // Fishing minigame (right side).
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(70.0),
                    top: Val::Percent(26.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(8.0),
                    padding: UiRect::all(Val::Px(10.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    ..Default::default()
                },
                BackgroundColor(Color::srgba(0.18, 0.26, 0.34, 0.92)),
                BorderColor::all(Color::srgb(0.86, 0.74, 0.50)),
                FishWidget,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|w| {
                w.spawn((Node { width: Val::Px(46.0), height: Val::Px(300.0), border_radius: BorderRadius::all(Val::Px(8.0)), ..Default::default() }, BackgroundColor(Color::srgb(0.38, 0.66, 0.86)), Pickable::IGNORE))
                    .with_children(|track| {
                        track.spawn((
                            Node { position_type: PositionType::Absolute, left: Val::Px(3.0), right: Val::Px(3.0), bottom: Val::Percent(0.0), height: Val::Percent(20.0), border_radius: BorderRadius::all(Val::Px(6.0)), ..Default::default() },
                            BackgroundColor(Color::srgba(0.50, 0.92, 0.42, 0.78)),
                            FishBar,
                            Pickable::IGNORE,
                        ));
                        track.spawn((
                            Node { position_type: PositionType::Absolute, left: Val::Px(4.0), width: Val::Px(36.0), height: Val::Px(36.0), bottom: Val::Percent(50.0), ..Default::default() },
                            ImageNode::default(),
                            FishIcon,
                            Pickable::IGNORE,
                        ));
                        track.spawn((
                            Node { position_type: PositionType::Absolute, left: Val::Px(11.0), width: Val::Px(24.0), height: Val::Px(24.0), bottom: Val::Percent(30.0), ..Default::default() },
                            ImageNode::new(icons.glyph(Glyph::Star)),
                            FishTreasure,
                            Visibility::Hidden,
                            Pickable::IGNORE,
                        ));
                    });
                w.spawn((
                    Node { width: Val::Px(12.0), height: Val::Px(300.0), border_radius: BorderRadius::all(Val::Px(6.0)), overflow: Overflow::clip(), flex_direction: FlexDirection::ColumnReverse, ..Default::default() },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4)),
                    Pickable::IGNORE,
                ))
                .with_children(|p| {
                    p.spawn((Node { width: Val::Percent(100.0), height: Val::Percent(2.0), ..Default::default() }, BackgroundColor(Color::srgb(1.0, 0.82, 0.28)), FishProgress, Pickable::IGNORE));
                });
            });

            // Frame-time overlay (bottom-left) and developer badge.
            root.spawn((
                Node { position_type: PositionType::Absolute, left: Val::Px(14.0), bottom: Val::Px(14.0), padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(8.0)), ..Default::default() },
                BackgroundColor(Color::srgba(0.05, 0.07, 0.09, 0.80)),
                HudVis::Perf,
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_children(|p| txt(p, fonts, 12.0, false, Color::srgb(0.80, 1.0, 0.86), HudText::Perf));
            root.spawn((
                Text::new("MODO DEV · F5–F8 hora · F9 estação · F10 clima · N dormir · P relógio"),
                fonts.font(11.0, true),
                TextColor(Color::srgb(1.0, 0.70, 0.55)),
                Node { position_type: PositionType::Absolute, left: Val::Px(14.0), bottom: Val::Px(52.0), ..Default::default() },
                HudVis::Dev,
                Visibility::Hidden,
                Pickable::IGNORE,
            ));
        });
}

fn buff_name(kind: u8) -> &'static str {
    match kind {
        BUFF_VIGOR => "Vigor",
        BUFF_HARVEST => "Colheita",
        BUFF_FISHING => "Reflexos",
        BUFF_SPEED => "Passo leve",
        BUFF_MINING => "Garimpo",
        _ => "",
    }
}

pub fn season_glyph(season: Season) -> Glyph {
    match season {
        Season::Primavera => Glyph::Spring,
        Season::Verao => Glyph::Summer,
        Season::Outono => Glyph::Autumn,
        Season::Inverno => Glyph::Winter,
    }
}

pub fn weather_glyph(w: Weather) -> Glyph {
    match w {
        Weather::Sunny => Glyph::Sun,
        Weather::Breezy => Glyph::Breeze,
        Weather::Rainy => Glyph::Rain,
    }
}

/// `HH:MM` in ten-minute steps, like the 2D HUD.
pub fn clock_text(minutes: f32) -> String {
    let total = minutes.max(0.0) as u32;
    format!("{:02}:{:02}", (total / 60) % 24, (total % 60) / 10 * 10)
}

fn tier_label(tier: u8) -> &'static str {
    match tier {
        1 => " [Normal]",
        2 => " [Cobre]",
        3 => " [Prata]",
        4 => " [Ouro]",
        5 => " [Mithril]",
        _ => "",
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: ResMut<UiState>,
    sim: Res<SimResource>,
    store: Res<SaveStore>,
    dev: Res<DevMode>,
    mut icons: ResMut<UiIcons>,
    mut images: ResMut<Assets<Image>>,
    mut telemetry: ResMut<FrameTelemetry>,
    mut vis_q: Query<(&HudVis, &mut Visibility)>,
    mut text_q: Query<(&HudText, &mut Text, Option<&mut Node>)>,
    mut img_q: Query<(&HudImg, &mut ImageNode, Option<&mut Visibility>), Without<HudVis>>,
    mut fill_q: Query<(&HudFill, &mut Node), Without<HudText>>,
    mut buttons: Query<&mut UiButton>,
    profile: Res<crate::materials::GraphicsProfile>,
) {
    if keys.just_pressed(KeyCode::F2) {
        ui.hud_visible = !ui.hud_visible;
    }
    if keys.just_pressed(KeyCode::F3) {
        telemetry.show_overlay = !telemetry.show_overlay;
    }
    let g = &sim.game;
    let show = ui.screen != Screen::MainMenu && ui.hud_visible;
    let toast_on = g.toast_timer > 0.0 && !clean(&g.toast_text).is_empty();
    let hint = clean(&g.context_hint);
    let hint_on = !hint.is_empty() && ui.accepts_world_input() && !g.modal_open() && g.fishing.mode == FishingMode::Idle;
    for (v, mut vis) in &mut vis_q {
        let on = match v {
            HudVis::Root => show,
            HudVis::Toast => toast_on,
            HudVis::Hint => hint_on,
            HudVis::Perf => telemetry.show_overlay,
            HudVis::Dev => dev.0,
        };
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
    if !show {
        return;
    }

    let stats = telemetry.show_overlay.then(|| telemetry.stats());
    for (kind, mut t, node) in &mut text_q {
        let s: Option<String> = match *kind {
            HudText::Farm => Some(clean(&store.active().map(|p| p.name.clone()).unwrap_or_else(|| "Fazenda Vale Verde".into()))),
            HudText::Map => Some(if g.map == MapId::Mine { format!("{} · Andar {}/100", g.map.name(), g.mine_floor) } else { g.map.name().to_string() }),
            HudText::Date => Some(format!("Dia {} · {} (Ano {})", g.day, g.season.name(), g.year)),
            HudText::Weather => Some(g.weather.name().to_string()),
            HudText::Time => Some(clock_text(g.minutes)),
            HudText::Gold => Some(if g.pending_shipping_gold > 0 { format!("{}g   +{}g amanhã", g.gold, g.pending_shipping_gold) } else { format!("{}g", g.gold) }),
            HudText::Energy => Some(format!("{}/{}", g.energy.max(0), g.max_energy)),
            HudText::Water => Some(format!("{}/{}", g.water_charges.max(0), g.max_water)),
            HudText::Skills => {
                let mut s = (0..SKILL_COUNT).map(|i| format!("{} {}", SKILL_NAMES[i], g.skill_level(i))).collect::<Vec<_>>().join(" · ");
                if g.skill_points > 0 {
                    s.push_str(&format!(" · {} {} (H)", g.skill_points, if g.skill_points == 1 { "ponto" } else { "pontos" }));
                }
                Some(s)
            }
            HudText::Buff => {
                let active = g.buff_kind != 0 && g.buff_minutes > 0.0;
                if let Some(mut n) = node {
                    let d = if active { Display::Flex } else { Display::None };
                    if n.display != d {
                        n.display = d;
                    }
                }
                active.then(|| format!("Bônus: {} · {} min", buff_name(g.buff_kind), g.buff_minutes.ceil() as u32))
            }
            HudText::Mine => {
                let in_mine = g.map == MapId::Mine;
                if let Some(mut n) = node {
                    let d = if in_mine { Display::Flex } else { Display::None };
                    if n.display != d {
                        n.display = d;
                    }
                }
                in_mine.then(|| {
                    let needed = g.mine_stairs_needed();
                    format!("{} · Rochas {}/{} · Profundidade máxima {}", mine_biome(g.mine_floor), g.mine_broken.min(needed), needed, g.mine_deepest)
                })
            }
            HudText::Toast => toast_on.then(|| clean(&g.toast_text)),
            HudText::Hint => hint_on.then(|| hint.clone()),
            HudText::ItemLabel => {
                let slot = g.inv[g.selected_slot.min(g.inv.len() - 1)];
                Some(if slot.item == 0 || slot.count == 0 {
                    "Mão livre — clique ou aperte E para colher, conversar ou fazer carinho".to_string()
                } else {
                    clean(&format!("{}{} — {}", item_name(slot.item), tier_label(item_tier(g, slot.item)), item_desc(slot.item)))
                })
            }
            HudText::Mute => Some(if ui.muted { "Som: desligado".into() } else { "Som: ligado".into() }),
            HudText::Perf => stats.map(|s| format!("{} · {:.0} FPS · P50 {:.1} ms · P95 {:.1} · P99 {:.1} · máx {:.1} · travadas >50 ms: {}", profile.label(), s.fps, s.p50, s.p95, s.p99, s.max, telemetry.stutters_50ms)),
            HudText::Count(i) => {
                let slot = g.inv[i];
                Some(if slot.item != 0 && slot.count > 0 && (slot.count > 1 || slot.item >= 10) { slot.count.to_string() } else { String::new() })
            }
        };
        if let Some(s) = s {
            if t.0 != s {
                t.0 = s;
            }
        }
    }

    for (kind, mut img, vis) in &mut img_q {
        let want = match *kind {
            HudImg::Season => icons.glyph(season_glyph(g.season)),
            HudImg::Weather => icons.glyph(weather_glyph(g.weather)),
            HudImg::Slot(i) => {
                let slot = g.inv[i];
                let has = slot.item != 0 && slot.count > 0;
                if let Some(mut v) = vis {
                    let w = if has { Visibility::Inherited } else { Visibility::Hidden };
                    if *v != w {
                        *v = w;
                    }
                }
                if !has {
                    continue;
                }
                icons.item(&mut images, slot.item, item_tier(g, slot.item))
            }
        };
        if img.image != want {
            img.image = want;
        }
    }

    for (kind, mut n) in &mut fill_q {
        let pct = match kind {
            HudFill::Energy => g.energy.max(0) as f32 / g.max_energy.max(1) as f32,
            HudFill::Water => g.water_charges.max(0) as f32 / g.max_water.max(1) as f32,
        };
        let want = Val::Percent((pct * 100.0).clamp(0.0, 100.0));
        if n.width != want {
            n.width = want;
        }
    }

    for mut b in &mut buttons {
        let want = match &b.action {
            Action::SelectSlot(i) => Some(if *i == g.selected_slot { BtnKind::SlotActive } else { BtnKind::Slot }),
            Action::TogglePanel(p) => Some(if ui.panel == Some(*p) || (*p == Panel::Kitchen && g.kitchen_open) { BtnKind::HudActive } else { BtnKind::Hud }),
            _ => None,
        };
        if let Some(k) = want {
            if b.kind != k {
                b.kind = k;
            }
        }
    }
}

/// Fishing minigame widget (shown only while reeling).
#[allow(clippy::type_complexity)]
pub fn update_fishing_widget(
    sim: Res<SimResource>,
    ui: Res<UiState>,
    mut icons: ResMut<UiIcons>,
    mut images: ResMut<Assets<Image>>,
    mut widget: Query<&mut Visibility, (With<FishWidget>, Without<FishTreasure>)>,
    mut bar: Query<(&mut Node, &mut BackgroundColor), (With<FishBar>, Without<FishIcon>, Without<FishTreasure>, Without<FishProgress>)>,
    mut fish: Query<(&mut Node, &mut ImageNode), (With<FishIcon>, Without<FishBar>, Without<FishTreasure>, Without<FishProgress>)>,
    mut treasure: Query<(&mut Node, &mut Visibility), (With<FishTreasure>, Without<FishBar>, Without<FishIcon>, Without<FishProgress>, Without<FishWidget>)>,
    mut progress: Query<&mut Node, (With<FishProgress>, Without<FishBar>, Without<FishIcon>, Without<FishTreasure>)>,
) {
    let f = &sim.game.fishing;
    let on = f.mode == FishingMode::Reeling && ui.screen == Screen::Playing;
    if let Ok(mut v) = widget.single_mut() {
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    if !on {
        return;
    }
    if let Ok((mut n, mut bg)) = bar.single_mut() {
        n.bottom = Val::Percent(f.bar_pos * 100.0);
        n.height = Val::Percent(f.bar_size * 100.0);
        let on_fish = f.fish_pos >= f.bar_pos - 0.03 && f.fish_pos <= f.bar_pos + f.bar_size + 0.03;
        bg.0 = if on_fish { Color::srgba(0.50, 0.95, 0.42, 0.85) } else { Color::srgba(0.95, 0.85, 0.40, 0.70) };
    }
    if let Ok((mut n, mut img)) = fish.single_mut() {
        n.bottom = Val::Percent((f.fish_pos * 100.0 - 6.0).clamp(0.0, 92.0));
        let h = icons.item(&mut images, ITEM_FISH_BASE + f.fish_idx as u16, 0);
        if img.image != h {
            img.image = h;
        }
    }
    if let Ok((mut n, mut v)) = treasure.single_mut() {
        if !f.has_treasure {
            *v = Visibility::Hidden;
        } else {
            *v = Visibility::Inherited;
            n.bottom = Val::Percent(if f.treasure_claimed { 92.0 } else { (f.treasure_pos * 100.0 - 4.0).clamp(0.0, 92.0) });
        }
    }
    if let Ok(mut n) = progress.single_mut() {
        n.height = Val::Percent((f.progress * 100.0).clamp(2.0, 100.0));
    }
}
