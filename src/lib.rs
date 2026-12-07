//! `vox_hud`: a performance stats overlay for Bevy, anchored to the top-right corner.
//!
//! Add [`PerfHudPlugin`] and the overlay shows hardware names, FPS and frame time, a
//! frame-time graph, 1% / 0.1% lows, the longest frame, CPU / RAM / GPU / VRAM usage, a
//! memory breakdown and a list of render settings. Everything it can read from Bevy it fills
//! in by itself. What Bevy cannot know (GPU busy %, your upscaler, ray tracing on/off, a
//! VRAM budget from a vendor API) you supply through [`PerfHudExtras`]; rows with no data
//! are hidden rather than faked.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use vox_hud::{PerfHudExtras, PerfHudPlugin};
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, PerfHudPlugin::default()))
//!     .add_systems(Update, |mut hud: ResMut<PerfHudExtras>| {
//!         hud.set_setting("UPSCALER", "OFF");
//!     })
//!     .run();
//! ```
//!
//! Press F3 to toggle it (see [`PerfHudConfig::toggle_key`]).

mod stats;
mod ui;

use bevy::diagnostic::{EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use std::time::Duration;

pub use stats::FrameStats;

/// Adds the overlay and the diagnostics plugins it reads from (if not already added).
#[derive(Default)]
pub struct PerfHudPlugin {
    /// Starting configuration; change it later through the [`PerfHudConfig`] resource.
    pub config: PerfHudConfig,
}

/// Overlay configuration. Changing this resource at runtime takes effect on the next refresh.
#[derive(Resource, Clone, Debug)]
pub struct PerfHudConfig {
    /// Show the overlay.
    pub enabled: bool,
    /// Key that toggles [`Self::enabled`]. `None` disables the shortcut.
    pub toggle_key: Option<KeyCode>,
    /// How often the text is refreshed. Frame times are sampled every frame regardless.
    pub refresh_interval: Duration,
    /// Font size in logical pixels. The panel width scales with it.
    pub font_size: f32,
    /// Frames at or under this rate's frame time draw green in the graph.
    pub target_fps: f32,
    /// Frames slower than this rate's frame time draw red in the graph.
    pub min_fps: f32,
    /// Number of bars in the frame-time graph (one per frame).
    pub graph_frames: usize,
    /// Frames kept for the 1% / 0.1% lows and longest frame.
    pub history_frames: usize,
    /// Frames in this first stretch after startup (shader compiles, asset loads) are left
    /// out of the lows. Call [`FrameStats::clear`] to restart the window yourself.
    pub warmup: Duration,
    /// Distance from the window's top-right corner, in logical pixels.
    pub margin: f32,
    /// Panel background.
    pub background: Color,
    /// `GlobalZIndex` of the panel.
    pub z_index: i32,
    /// Fill the memory breakdown from wgpu's allocator report when [`PerfHudExtras::memory`]
    /// is empty (Vulkan and DX12 only; needs the `render` feature).
    pub auto_gpu_memory: bool,
    /// Add Bevy's `RenderDiagnosticsPlugin` so the GPU row shows render pass time
    /// (timestamp queries: Vulkan and DX12; costs a little GPU time). Needs the `render` feature.
    pub gpu_timings: bool,
}

impl Default for PerfHudConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            toggle_key: Some(KeyCode::F3),
            refresh_interval: Duration::from_millis(200),
            font_size: 13.0,
            target_fps: 60.0,
            min_fps: 30.0,
            graph_frames: 120,
            history_frames: 3000,
            warmup: Duration::from_secs(2),
            margin: 8.0,
            background: Color::srgba(0.02, 0.03, 0.05, 0.82),
            z_index: i32::MAX - 64,
            auto_gpu_memory: true,
            gpu_timings: true,
        }
    }
}

/// Values the overlay can't measure itself. Fill in what your game knows; leave the rest.
#[derive(Resource, Default, Clone, Debug)]
pub struct PerfHudExtras {
    /// GPU busy percentage (0–100), e.g. from NVML, ADLX or a platform API.
    pub gpu_usage: Option<f32>,
    /// VRAM in use and the budget, in bytes. Overrides the wgpu allocator figures.
    pub vram: Option<VramUsage>,
    /// Memory breakdown rows. When empty, the overlay may fill them from wgpu's allocator.
    pub memory: Vec<MemoryCategory>,
    /// Extra label/value rows at the bottom (RT, upscaler, frame gen, ...).
    pub settings: Vec<SettingRow>,
}

/// VRAM figures in bytes.
#[derive(Clone, Copy, Debug)]
pub struct VramUsage {
    /// Bytes in use by this process.
    pub used: u64,
    /// Bytes the process may use (OS budget or total VRAM).
    pub budget: u64,
}

/// One row of the memory breakdown.
#[derive(Clone, Debug)]
pub struct MemoryCategory {
    /// Row label.
    pub label: String,
    /// Size in bytes.
    pub bytes: u64,
    /// Label and bar color.
    pub color: Color,
}

/// One label/value row in the settings section.
#[derive(Clone, Debug)]
pub struct SettingRow {
    /// Left-hand label, e.g. `UPSCALER`.
    pub label: String,
    /// Right-hand value, e.g. `FSR 4 (4.1.2)`.
    pub value: String,
    /// Optional value color; defaults to the HUD's value color.
    pub color: Option<Color>,
}

impl PerfHudExtras {
    /// Set (or add) a settings row by label.
    pub fn set_setting(&mut self, label: impl Into<String>, value: impl Into<String>) {
        let label = label.into();
        let value = value.into();
        match self.settings.iter_mut().find(|r| r.label == label) {
            Some(row) => row.value = value,
            None => self.settings.push(SettingRow {
                label,
                value,
                color: None,
            }),
        }
    }

    /// Remove a settings row by label.
    pub fn remove_setting(&mut self, label: &str) {
        self.settings.retain(|r| r.label != label);
    }

    /// Set (or add) a memory breakdown row by label. Rows are shown largest first.
    pub fn set_memory(&mut self, label: impl Into<String>, bytes: u64, color: Color) {
        let label = label.into();
        match self.memory.iter_mut().find(|r| r.label == label) {
            Some(row) => {
                row.bytes = bytes;
                row.color = color;
            }
            None => self.memory.push(MemoryCategory {
                label,
                bytes,
                color,
            }),
        }
    }
}

/// System sets, so you can order your own systems (e.g. filling [`PerfHudExtras`]) before
/// the overlay refreshes.
#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum PerfHudSystems {
    /// Samples the frame time every frame.
    Sample,
    /// Rebuilds the overlay text on the refresh timer.
    Refresh,
}

impl Plugin for PerfHudPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        }
        if !app.is_plugin_added::<EntityCountDiagnosticsPlugin>() {
            app.add_plugins(EntityCountDiagnosticsPlugin::default());
        }
        #[cfg(feature = "sysinfo")]
        if !app.is_plugin_added::<bevy::diagnostic::SystemInformationDiagnosticsPlugin>() {
            app.add_plugins(bevy::diagnostic::SystemInformationDiagnosticsPlugin);
        }

        #[cfg(feature = "render")]
        if self.config.gpu_timings
            && !app.is_plugin_added::<bevy::render::diagnostic::RenderDiagnosticsPlugin>()
        {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        }

        let config = self.config.clone();
        app.insert_resource(FrameStats::new(config.history_frames))
            .insert_resource(config.clone())
            .init_resource::<PerfHudExtras>()
            .init_resource::<ui::GpuAllocatorSnapshot>()
            .configure_sets(
                Update,
                PerfHudSystems::Sample.before(PerfHudSystems::Refresh),
            )
            .add_systems(Startup, ui::spawn_panel)
            .add_systems(
                Update,
                (
                    (stats::sample_frame_time, ui::toggle).in_set(PerfHudSystems::Sample),
                    ui::refresh
                        .run_if(on_timer(config.refresh_interval))
                        .in_set(PerfHudSystems::Refresh),
                    ui::update_graph.in_set(PerfHudSystems::Refresh),
                ),
            );

        #[cfg(feature = "render")]
        app.add_systems(
            Update,
            ui::poll_gpu_allocator
                .run_if(on_timer(Duration::from_secs(1)))
                .before(PerfHudSystems::Refresh),
        );
    }
}
