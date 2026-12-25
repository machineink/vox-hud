//! A small debug panel with folding sections, read-only values, checkboxes, sliders,
//! dropdowns and buttons. The game declares what it wants each frame (immediate mode); the
//! menu keeps the widget state, draws it, and writes edits back into your values.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use vox_hud::{DebugMenu, DebugMenuPlugin};
//!
//! #[derive(Resource, Default)]
//! struct Lighting { azimuth: f32, shadows: bool }
//!
//! fn debug_ui(mut menu: ResMut<DebugMenu>, mut light: ResMut<Lighting>) {
//!     menu.section("Lighting")
//!         .slider("Sun azimuth", &mut light.azimuth, -3.14..=3.14)
//!         .checkbox("Shadows", &mut light.shadows);
//! }
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, DebugMenuPlugin::default()))
//!     .init_resource::<Lighting>()
//!     .add_systems(Update, debug_ui)
//!     .run();
//! ```
//!
//! The menu needs a visible cursor. F4 shows and hides it ([`DebugMenuConfig::toggle_key`]).
//! While it is hidden, declaring widgets costs almost nothing.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use crate::ui::palette;

/// Adds the debug menu. Independent of [`crate::PerfHudPlugin`]; use either or both.
#[derive(Default)]
pub struct DebugMenuPlugin {
    /// Starting configuration; change it later through the [`DebugMenuConfig`] resource.
    pub config: DebugMenuConfig,
}

/// Debug menu configuration. Changing this resource at runtime takes effect on the next frame.
#[derive(Resource, Clone, Debug)]
pub struct DebugMenuConfig {
    /// Show the menu.
    pub open: bool,
    /// Key that shows and hides the menu. `None` disables the shortcut.
    pub toggle_key: Option<KeyCode>,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Panel width in logical pixels.
    pub width: f32,
    /// Distance from the window's top-left corner, in logical pixels.
    pub margin: f32,
    /// Panel background.
    pub background: Color,
    /// `GlobalZIndex` of the panel.
    pub z_index: i32,
}

impl Default for DebugMenuConfig {
    fn default() -> Self {
        Self {
            open: false,
            toggle_key: Some(KeyCode::F4),
            font_size: 12.0,
            width: 250.0,
            margin: 8.0,
            background: Color::srgba(0.10, 0.10, 0.11, 0.92),
            z_index: i32::MAX - 65,
        }
    }
}

type Key = (String, String);

#[derive(Clone, PartialEq, Debug)]
enum Kind {
    Text(String),
    Check(bool),
    Slider {
        value: f32,
        min: f32,
        max: f32,
        decimals: usize,
    },
    Select {
        options: Vec<String>,
        selected: usize,
    },
    Button,
}

impl Kind {
    fn tag(&self) -> u8 {
        match self {
            Kind::Text(_) => 0,
            Kind::Check(_) => 1,
            Kind::Slider { .. } => 2,
            Kind::Select { .. } => 3,
            Kind::Button => 4,
        }
    }
}

#[derive(Clone, Debug)]
struct Item {
    section: String,
    label: String,
    kind: Kind,
}

/// A change the user made, waiting for the next declaration of that widget.
#[derive(Clone, Copy, Debug)]
enum Edit {
    Toggle,
    /// 0..=1 along the slider track.
    Fraction(f32),
    Index(usize),
    Click,
}

/// The debug menu's widgets and state. Declare widgets from any system each frame.
#[derive(Resource, Default)]
pub struct DebugMenu {
    open: bool,
    declared: Vec<Item>,
    edits: HashMap<Key, Edit>,
    collapsed: HashSet<String>,
    dropdown: Option<Key>,
    dragging: Option<Key>,
    pointer_over: bool,
}

impl DebugMenu {
    /// Whether the menu is showing. Skip expensive value gathering when it is not.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the cursor is over the menu. Use it to keep clicks and the mouse wheel from
    /// also reaching the game.
    pub fn pointer_over(&self) -> bool {
        self.open && self.pointer_over
    }

    /// Start or continue a section. Sections show in the order they are first declared.
    pub fn section(&mut self, title: impl Into<String>) -> Section<'_> {
        Section {
            menu: self,
            title: title.into(),
        }
    }
}

/// Declares widgets in one section. Get it from [`DebugMenu::section`].
pub struct Section<'a> {
    menu: &'a mut DebugMenu,
    title: String,
}

impl Section<'_> {
    fn key(&self, label: &str) -> Key {
        (self.title.clone(), label.to_string())
    }

    fn push(&mut self, label: &str, kind: Kind) {
        self.menu.declared.push(Item {
            section: self.title.clone(),
            label: label.to_string(),
            kind,
        });
    }

    /// A read-only value.
    pub fn text(mut self, label: &str, value: impl std::fmt::Display) -> Self {
        if self.menu.open {
            self.push(label, Kind::Text(value.to_string()));
        }
        self
    }

    /// A checkbox bound to `value`.
    pub fn checkbox(mut self, label: &str, value: &mut bool) -> Self {
        if self.menu.open {
            if let Some(Edit::Toggle) = self.menu.edits.remove(&self.key(label)) {
                *value = !*value;
            }
            self.push(label, Kind::Check(*value));
        }
        self
    }

    /// A slider bound to `value`, two decimals shown.
    pub fn slider(self, label: &str, value: &mut f32, range: RangeInclusive<f32>) -> Self {
        self.slider_precise(label, value, range, 2)
    }

    /// A slider bound to `value`, with `decimals` digits shown (and kept).
    pub fn slider_precise(
        mut self,
        label: &str,
        value: &mut f32,
        range: RangeInclusive<f32>,
        decimals: usize,
    ) -> Self {
        if self.menu.open {
            let (min, max) = (*range.start(), *range.end());
            if let Some(Edit::Fraction(f)) = self.menu.edits.remove(&self.key(label)) {
                let scale = 10f32.powi(decimals as i32);
                *value = ((min + (max - min) * f.clamp(0.0, 1.0)) * scale).round() / scale;
            }
            self.push(
                label,
                Kind::Slider {
                    value: *value,
                    min,
                    max,
                    decimals,
                },
            );
        }
        self
    }

    /// A whole-number slider bound to `value`.
    pub fn slider_int(self, label: &str, value: &mut i32, range: RangeInclusive<i32>) -> Self {
        let mut v = *value as f32;
        let out = self.slider_precise(
            label,
            &mut v,
            *range.start() as f32..=*range.end() as f32,
            0,
        );
        *value = v.round() as i32;
        out
    }

    /// A dropdown bound to `selected`, an index into `options`.
    pub fn select(mut self, label: &str, selected: &mut usize, options: &[&str]) -> Self {
        if self.menu.open {
            if let Some(Edit::Index(i)) = self.menu.edits.remove(&self.key(label))
                && i < options.len()
            {
                *selected = i;
            }
            self.push(
                label,
                Kind::Select {
                    options: options.iter().map(|s| s.to_string()).collect(),
                    selected: (*selected).min(options.len().saturating_sub(1)),
                },
            );
        }
        self
    }

    /// A button. `clicked` is set to `true` for the frame after a click and left alone
    /// otherwise, so one `bool` can serve several buttons.
    pub fn button(mut self, label: &str, clicked: &mut bool) -> Self {
        if self.menu.open {
            if let Some(Edit::Click) = self.menu.edits.remove(&self.key(label)) {
                *clicked = true;
            }
            self.push(label, Kind::Button);
        }
        self
    }
}

impl Plugin for DebugMenuPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.config.clone())
            .insert_resource(DebugMenu {
                open: self.config.open,
                ..default()
            })
            .init_resource::<Built>()
            .add_systems(PreUpdate, toggle.after(bevy::input::InputSystems))
            .add_systems(PreUpdate, interact.after(toggle))
            // After the game's systems have declared this frame's widgets.
            .add_systems(Last, render);
    }
}

// ---- layout -------------------------------------------------------------------------------

const CHAR_WIDTH: f32 = 0.6;

const BOX: Color = Color::srgba(0.0, 0.0, 0.0, 0.45);
const HEADER_BG: Color = Color::srgba(1.0, 1.0, 1.0, 0.07);
const FILL: Color = Color::srgba(0.45, 0.85, 1.0, 0.35);
const OPTION_BG: Color = Color::srgba(1.0, 1.0, 1.0, 0.05);

#[derive(Component)]
struct MenuRoot;

/// Where a click on this node goes.
#[derive(Component, Clone, Debug)]
enum Hit {
    Header(String),
    Check(Key),
    Slider(Key),
    Select(Key),
    Button(Key),
    Option(Key, usize),
}

/// One line of the panel.
#[derive(Clone, PartialEq, Debug)]
enum RowSig {
    Header(String, bool),
    Item(Key, u8),
    Option(Key, usize),
}

struct RowEnts {
    /// Value text (text, select, slider, option label).
    text: Option<Entity>,
    /// Slider fill, or the checkbox tick.
    fill: Option<Entity>,
}

#[derive(Resource, Default)]
struct Built {
    root: Option<Entity>,
    sigs: Vec<RowSig>,
    ents: Vec<RowEnts>,
    font_size: f32,
    scroll_anchor: Option<Entity>,
}

fn toggle(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut config: ResMut<DebugMenuConfig>,
    mut menu: ResMut<DebugMenu>,
) {
    if let (Some(keys), Some(key)) = (keys, config.toggle_key)
        && keys.just_pressed(key)
    {
        config.open = !config.open;
    }
    if menu.open != config.open {
        menu.open = config.open;
        menu.edits.clear();
        menu.dropdown = None;
        menu.dragging = None;
    }
}

/// Fraction (0..=1) of `x` along the node, if the cursor is over its row.
fn local(node: &ComputedNode, tf: &UiGlobalTransform, cursor: Vec2) -> Option<Vec2> {
    node.normalize_point(*tf, cursor)
        .map(|p| p + Vec2::splat(0.5))
}

fn inside(p: Option<Vec2>) -> bool {
    p.is_some_and(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y))
}

#[allow(clippy::too_many_arguments)]
fn interact(
    mut menu: ResMut<DebugMenu>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    root: Query<(&ComputedNode, &UiGlobalTransform), With<MenuRoot>>,
    hits: Query<(&Hit, &ComputedNode, &UiGlobalTransform)>,
    scroll: Res<bevy::input::mouse::AccumulatedMouseScroll>,
    built: Res<Built>,
    mut positions: Query<&mut ScrollPosition>,
    config: Res<DebugMenuConfig>,
) {
    menu.pointer_over = false;
    if !menu.open {
        return;
    }
    let (Some(mouse), Ok(window)) = (mouse, windows.single()) else {
        return;
    };
    let Some(cursor) = window.physical_cursor_position() else {
        menu.dragging = None;
        return;
    };
    let over = root
        .single()
        .is_ok_and(|(n, t)| inside(local(n, t, cursor)));
    menu.pointer_over = over;

    // Wheel scrolls the panel when it is taller than the window.
    if over
        && scroll.delta.y != 0.0
        && let Some(anchor) = built.scroll_anchor
        && let Ok(mut pos) = positions.get_mut(anchor)
    {
        pos.y = (pos.y - scroll.delta.y * config.font_size * 3.0).max(0.0);
    }

    if !mouse.pressed(MouseButton::Left) {
        menu.dragging = None;
    }
    let pressed = mouse.just_pressed(MouseButton::Left);

    // Dragging a slider follows the cursor even outside its track.
    if let Some(key) = menu.dragging.clone() {
        for (hit, node, tf) in &hits {
            if let Hit::Slider(k) = hit
                && *k == key
                && let Some(p) = local(node, tf, cursor)
            {
                menu.edits.insert(key.clone(), Edit::Fraction(p.x));
            }
        }
        return;
    }
    if !pressed {
        return;
    }
    let mut handled = false;
    for (hit, node, tf) in &hits {
        let Some(p) = local(node, tf, cursor) else {
            continue;
        };
        if !inside(Some(p)) {
            continue;
        }
        handled = true;
        match hit {
            Hit::Header(s) => {
                if !menu.collapsed.remove(s) {
                    menu.collapsed.insert(s.clone());
                }
            }
            Hit::Check(k) => {
                menu.edits.insert(k.clone(), Edit::Toggle);
            }
            Hit::Button(k) => {
                menu.edits.insert(k.clone(), Edit::Click);
            }
            Hit::Slider(k) => {
                menu.edits.insert(k.clone(), Edit::Fraction(p.x));
                menu.dragging = Some(k.clone());
            }
            Hit::Select(k) => {
                menu.dropdown = if menu.dropdown.as_ref() == Some(k) {
                    None
                } else {
                    Some(k.clone())
                };
            }
            Hit::Option(k, i) => {
                menu.edits.insert(k.clone(), Edit::Index(*i));
                menu.dropdown = None;
            }
        }
        break;
    }
    if !handled {
        menu.dropdown = None;
    }
}

fn render(
    mut commands: Commands,
    mut menu: ResMut<DebugMenu>,
    config: Res<DebugMenuConfig>,
    mut built: ResMut<Built>,
    mut texts: Query<&mut Text>,
    mut nodes: Query<&mut Node>,
) {
    let declared = std::mem::take(&mut menu.declared);
    if !menu.open {
        if let Some(root) = built.root.take() {
            commands.entity(root).despawn();
            built.sigs.clear();
            built.ents.clear();
        }
        return;
    }

    // Group by section in first-declared order.
    let mut order: Vec<String> = Vec::new();
    for item in &declared {
        if !order.contains(&item.section) {
            order.push(item.section.clone());
        }
    }
    let mut sigs = Vec::new();
    // For each row: the item it shows, if any, and the option index for option rows.
    let mut rows: Vec<(Option<&Item>, Option<usize>)> = Vec::new();
    for section in &order {
        let folded = menu.collapsed.contains(section);
        sigs.push(RowSig::Header(section.clone(), folded));
        rows.push((None, None));
        if folded {
            continue;
        }
        for item in declared.iter().filter(|i| &i.section == section) {
            let key = (item.section.clone(), item.label.clone());
            sigs.push(RowSig::Item(key.clone(), item.kind.tag()));
            rows.push((Some(item), None));
            if let Kind::Select { options, .. } = &item.kind
                && menu.dropdown.as_ref() == Some(&key)
            {
                for i in 0..options.len() {
                    sigs.push(RowSig::Option(key.clone(), i));
                    rows.push((Some(item), Some(i)));
                }
            }
        }
    }

    let rebuild = built.root.is_none() || built.sigs != sigs || built.font_size != config.font_size;
    if rebuild {
        if let Some(root) = built.root.take() {
            commands.entity(root).despawn();
        }
        let root = spawn_panel(&mut commands, &config, &sigs, &rows, &menu, &mut built);
        built.root = Some(root);
        built.sigs = sigs;
        built.font_size = config.font_size;
        return;
    }

    // Same shape: update values in place.
    let decimals_text = |kind: &Kind| match kind {
        Kind::Text(s) => s.clone(),
        Kind::Slider {
            value, decimals, ..
        } => format!("{value:.decimals$}"),
        Kind::Select { options, selected } => format!("{} v", options[*selected]),
        _ => String::new(),
    };
    for (row, ents) in rows.iter().zip(&built.ents) {
        let (Some(item), None) = row else { continue };
        if let Some(e) = ents.text
            && let Ok(mut t) = texts.get_mut(e)
        {
            let s = decimals_text(&item.kind);
            if t.0 != s {
                t.0 = s;
            }
        }
        if let Some(e) = ents.fill
            && let Ok(mut n) = nodes.get_mut(e)
        {
            match &item.kind {
                Kind::Slider {
                    value, min, max, ..
                } => {
                    let f = if max > min {
                        ((value - min) / (max - min)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    n.width = percent(f * 100.0);
                }
                Kind::Check(on) => {
                    n.display = if *on { Display::Flex } else { Display::None };
                }
                _ => {}
            }
        }
    }
}

fn dark_text(fs: f32, s: impl Into<String>, color: Color) -> impl Bundle {
    (Text::new(s), TextFont::from_font_size(fs), TextColor(color))
}

fn spawn_panel(
    commands: &mut Commands,
    config: &DebugMenuConfig,
    sigs: &[RowSig],
    rows: &[(Option<&Item>, Option<usize>)],
    menu: &DebugMenu,
    built: &mut Built,
) -> Entity {
    let fs = config.font_size;
    let root = commands
        .spawn((
            Name::new("DebugMenu"),
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                top: px(config.margin),
                left: px(config.margin),
                width: px(config.width),
                max_height: vh(96.0),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                padding: UiRect::axes(px(6.0), px(4.0)),
                row_gap: px(2.0),
                ..default()
            },
            ScrollPosition::default(),
            BackgroundColor(config.background),
            GlobalZIndex(config.z_index),
        ))
        .id();
    built.scroll_anchor = Some(root);
    let title = commands
        .spawn((
            Node {
                justify_content: JustifyContent::Center,
                margin: UiRect::bottom(px(2.0)),
                ..default()
            },
            children![dark_text(fs, "Debug", palette::LABEL)],
        ))
        .id();
    commands.entity(root).add_child(title);

    built.ents.clear();
    for (sig, (item, option)) in sigs.iter().zip(rows) {
        let mut ents = RowEnts {
            text: None,
            fill: None,
        };
        let row = match sig {
            RowSig::Header(title, folded) => commands
                .spawn((
                    Node {
                        padding: UiRect::axes(px(4.0), px(1.0)),
                        margin: UiRect::top(px(3.0)),
                        ..default()
                    },
                    BackgroundColor(HEADER_BG),
                    Hit::Header(title.clone()),
                    children![dark_text(
                        fs,
                        format!("{} {title}", if *folded { ">" } else { "v" }),
                        palette::HEADER
                    )],
                ))
                .id(),
            RowSig::Option(key, i) => {
                let (Some(item), _) = (item, option) else {
                    continue;
                };
                let Kind::Select { options, selected } = &item.kind else {
                    continue;
                };
                let color = if i == selected {
                    palette::VALUE
                } else {
                    palette::LABEL
                };
                commands
                    .spawn((
                        Node {
                            width: percent(52.0),
                            align_self: AlignSelf::FlexEnd,
                            padding: UiRect::axes(px(4.0), px(1.0)),
                            ..default()
                        },
                        BackgroundColor(OPTION_BG),
                        Hit::Option(key.clone(), *i),
                        children![dark_text(fs, options[*i].clone(), color)],
                    ))
                    .id()
            }
            RowSig::Item(key, _) => {
                let Some(item) = item else { continue };
                let row = commands
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        padding: UiRect::horizontal(px(4.0)),
                        column_gap: px(fs * CHAR_WIDTH),
                        ..default()
                    })
                    .id();
                let label = commands
                    .spawn(dark_text(fs, item.label.clone(), palette::LABEL))
                    .id();
                let control = match &item.kind {
                    Kind::Text(s) => {
                        let t = commands
                            .spawn(dark_text(fs, s.clone(), palette::VALUE))
                            .id();
                        ents.text = Some(t);
                        t
                    }
                    Kind::Button => commands
                        .spawn((
                            Node {
                                padding: UiRect::axes(px(10.0), px(1.0)),
                                ..default()
                            },
                            BackgroundColor(HEADER_BG),
                            Hit::Button(key.clone()),
                            children![dark_text(fs, "click", palette::VALUE)],
                        ))
                        .id(),
                    Kind::Check(on) => {
                        let tick = commands
                            .spawn((
                                Node {
                                    width: px(fs - 4.0),
                                    height: px(fs - 4.0),
                                    display: if *on { Display::Flex } else { Display::None },
                                    ..default()
                                },
                                BackgroundColor(palette::VALUE),
                            ))
                            .id();
                        ents.fill = Some(tick);
                        commands
                            .spawn((
                                Node {
                                    width: px(fs + 2.0),
                                    height: px(fs + 2.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(BOX),
                                Hit::Check(key.clone()),
                            ))
                            .add_child(tick)
                            .id()
                    }
                    Kind::Slider {
                        value,
                        min,
                        max,
                        decimals,
                    } => {
                        let f = if max > min {
                            ((value - min) / (max - min)).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let fill = commands
                            .spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: px(0.0),
                                    top: px(0.0),
                                    bottom: px(0.0),
                                    width: percent(f * 100.0),
                                    ..default()
                                },
                                BackgroundColor(FILL),
                            ))
                            .id();
                        let t = commands
                            .spawn(dark_text(fs, format!("{value:.decimals$}"), palette::FPS))
                            .id();
                        ents.fill = Some(fill);
                        ents.text = Some(t);
                        commands
                            .spawn((
                                Node {
                                    width: percent(52.0),
                                    height: px(fs + 4.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(BOX),
                                Hit::Slider(key.clone()),
                            ))
                            .add_children(&[fill, t])
                            .id()
                    }
                    Kind::Select { options, selected } => {
                        let t = commands
                            .spawn(dark_text(
                                fs,
                                format!("{} v", options[*selected]),
                                palette::VALUE,
                            ))
                            .id();
                        ents.text = Some(t);
                        let open = menu.dropdown.as_ref() == Some(key);
                        commands
                            .spawn((
                                Node {
                                    width: percent(52.0),
                                    height: px(fs + 4.0),
                                    padding: UiRect::horizontal(px(4.0)),
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    ..default()
                                },
                                BackgroundColor(if open { HEADER_BG } else { BOX }),
                                Hit::Select(key.clone()),
                            ))
                            .add_child(t)
                            .id()
                    }
                };
                commands.entity(row).add_children(&[label, control]);
                row
            }
        };
        commands.entity(root).add_child(row);
        built.ents.push(ents);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> DebugMenu {
        DebugMenu {
            open: true,
            ..default()
        }
    }

    #[test]
    fn edits_write_back_once() {
        let mut m = menu();
        let (mut on, mut v, mut sel, mut clicked) = (false, 0.0f32, 0usize, false);
        m.edits.insert(("S".into(), "c".into()), Edit::Toggle);
        m.edits
            .insert(("S".into(), "v".into()), Edit::Fraction(0.25));
        m.edits.insert(("S".into(), "s".into()), Edit::Index(2));
        m.edits.insert(("S".into(), "b".into()), Edit::Click);
        for _ in 0..2 {
            m.section("S")
                .checkbox("c", &mut on)
                .slider("v", &mut v, 0.0..=2.0)
                .select("s", &mut sel, &["a", "b", "c"])
                .button("b", &mut clicked);
        }
        assert!(on && clicked && sel == 2);
        assert_eq!(v, 0.5);
        assert_eq!(m.declared.len(), 8);
        assert!(m.edits.is_empty());
    }

    #[test]
    fn closed_menu_declares_nothing() {
        let mut m = DebugMenu::default();
        let mut on = false;
        m.edits.insert(("S".into(), "c".into()), Edit::Toggle);
        m.section("S").checkbox("c", &mut on).text("t", 1);
        assert!(m.declared.is_empty() && !on);
    }

    #[test]
    fn slider_rounds_to_decimals() {
        let mut m = menu();
        let mut v = 0.0;
        m.edits
            .insert(("S".into(), "v".into()), Edit::Fraction(1.0 / 3.0));
        m.section("S").slider_precise("v", &mut v, 0.0..=1.0, 1);
        assert_eq!(v, 0.3);
    }
}
