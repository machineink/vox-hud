# vox_hud

A performance stats overlay for [Bevy](https://bevy.org) 0.20, pinned to the top-right corner.

![Full](docs/hud.png) ![Compact](docs/hud-compact.png)

![Mini](docs/hud-mini.png)

```rust
use bevy::prelude::*;
use vox_hud::PerfHudPlugin;

App::new()
    .add_plugins((DefaultPlugins, PerfHudPlugin::default()))
    .run();
```

Add it after `DefaultPlugins`. F3 cycles full → compact → mini → hidden (or set `PerfHudConfig::mode`).
Compact mode is a narrow panel with FPS, frame time, a short graph, lows, GPU time, RAM and network. Try it: `cargo run --release --example demo` (hold Space to add load).
Mini mode is one small line: FPS, frame time, GPU time, VRAM, RAM, ping, then your `PerfHudExtras::settings` (upscaler, RT, ...), so a game that sets `UPSCALER` shows it there. Bevy cannot read DLSS state itself; pass it in as a setting.

## What it shows

| Row | Source |
|---|---|
| CPU name, CPU %, system RAM | `SystemInformationDiagnosticsPlugin` (`sysinfo` feature; no data on wasm and iOS) |
| GPU name, backend | `RenderAdapterInfo` (`render` feature) |
| Session time | `Time<Real>` |
| FPS, frame time | frames counted over the last second (`FrameTimeDiagnosticsPlugin` until `warmup` ends) |
| Frame-time graph | one bar per frame; green at or under `target_fps`, yellow down to `min_fps`, red below |
| 1% low, 0.1% low, longest | average of the slowest 1% / 0.1% of the last `history_frames` frames (first `warmup` left out) |
| Real / generated FPS | `FrameGeneration`, fed by your game (hidden while it is `Off`) |
| GPU ms | sum of top-level render passes from `RenderDiagnosticsPlugin` (timestamp queries: Vulkan, DX12) |
| GPU % | only if you set `PerfHudExtras::gpu_usage` |
| RAM | this process, from sysinfo |
| RAM breakdown | `PerfHudExtras::ram_breakdown` plus the CPU copies of images and meshes Bevy still holds; the rest is "other" |
| VRAM | `PerfHudExtras::vram` if set, otherwise wgpu's allocator report (allocated / reserved; Vulkan, DX12) |
| VRAM breakdown | `PerfHudExtras::vram_breakdown` if set, otherwise the biggest wgpu allocations by label; the rest is "other" |
| Resolution, present mode, entities | primary `Window`, `EntityCountDiagnosticsPlugin` |
| NET in/out, packets/s, ping, loss | `NetworkStats`, fed by your netcode (hidden until it records something) |
| Anything else | `PerfHudExtras::settings` |

Rows with no data are hidden, never faked. Bevy has no portable way to read GPU busy %,
the OS VRAM budget or vendor settings (upscaler, frame generation, ray tracing), so the game
passes those in:

```rust
fn fill_hud(mut hud: ResMut<vox_hud::PerfHudExtras>) {
    hud.set_setting("RT", "ON");
    hud.set_setting("UPSCALER", "FSR 4 (4.1.2)");
    hud.set_vram_category("streamed textures", 1_700 << 20, Color::srgb(0.4, 0.6, 1.0));
    hud.set_ram_category("audio", 96 << 20, Color::srgb(1.0, 0.6, 0.25));
    hud.gpu_usage = Some(97.0); // e.g. from NVML / ADLX
}
```

Order such systems before `PerfHudSystems::Refresh` if you want them on the same refresh.

## Frame generation

The HUD can't detect generated frames, so the game marks them:

```rust
use vox_hud::{FrameGeneration, FrameGenerationState};

// Each update must show one frame. Run this before `PerfHudSystems::Sample`.
fn report(mut generation: ResMut<FrameGeneration>, /* your state */) {
    generation.state = FrameGenerationState::Running; // or Paused, Off
    if this_update_shows_a_generated_frame {
        generation.mark_generated(); // this update only
    }
}
```

![Real and generated rows](docs/hud-framegen.png)

The big FPS figure, frame time, graph and lows count every frame shown. While generation runs,
the real rate and the generated rate get their own rows, and generated frames draw violet in
the graph (yellow or red if they were slow). Real FPS is the one to watch for input lag.

## Network

Bevy has no networking of its own, so your transport reports traffic and the HUD turns it into
per-second rates:

```rust
fn on_packet(mut net: ResMut<vox_hud::NetworkStats>) {
    net.record_received(1200);                                // per packet in
    net.record_sent(80);                                      // per packet out
    net.set_rtt(std::time::Duration::from_millis(34));        // when measured
    net.set_jitter(std::time::Duration::from_millis(3));
    net.set_packet_loss(0.4);                                 // percent
}
```

Full mode shows traffic, packets per second, ping (+- jitter) and loss; compact shows traffic and ping.

## Debug menu

`DebugMenuPlugin` adds a separate panel for tweaking values at runtime, like the "Debug"
panel in many voxel engines: folding sections, read-only values, checkboxes, sliders,
dropdowns and buttons. vox_hud knows nothing about your camera or lighting, so the game
declares its own widgets every frame, bound to its own values:

```rust
fn debug_ui(mut menu: ResMut<DebugMenu>, mut light: ResMut<Lighting>, cam: Single<&Transform, With<Camera3d>>) {
    menu.section("Camera").text("Position", cam.translation);
    menu.section("Lighting")
        .slider("Sun azimuth", &mut light.azimuth, -3.14..=3.14)
        .checkbox("Filter shadows", &mut light.filter)
        .select("Tonemapping", &mut light.tonemap, &["None", "AgX", "TonyMcMapface"]);
}
```

![Debug menu](docs/debug-menu.png)

F4 shows and hides it (`DebugMenuConfig::toggle_key`); it needs a visible cursor. Edits are
written into your values the next time you declare the widget. While the menu is hidden,
declaring costs almost nothing, and `menu.is_open()` lets you skip gathering values.
`menu.pointer_over()` tells you when to keep clicks and the wheel away from the game.
Sections fold on click, the panel scrolls with the wheel when it is taller than the window,
and `cargo run --example demo` shows it (F4).

## Configuration

`PerfHudPlugin { config: PerfHudConfig { .. } }`, or change the `PerfHudConfig` resource at
runtime: `enabled`, `mode`, `toggle_key`, `refresh_interval` (text, default 200 ms; the graph updates
every frame), `font_size`, `target_fps`, `min_fps`, `graph_frames`, `history_frames`,
`warmup`, `margin`, `background`, `z_index`, `auto_gpu_memory`, `auto_ram_breakdown`, `gpu_timings`.

Process RAM is not broken down automatically beyond image and mesh data: Rust has no per-system
allocation tags. Count what you care about (audio buffers, world data, caches) and report it.

`gpu_timings` (on by default) adds Bevy's `RenderDiagnosticsPlugin`, which costs a little GPU
time. Turn it off for release builds you measure.

## Features

`sysinfo`, `render`, `picking` (all default). With none, the HUD still shows FPS, the graph,
lows, entities and your own rows.

## Linux build dependencies

Like any Bevy app: `libudev-dev libwayland-dev libxkbcommon-dev libasound2-dev` (Debian/Ubuntu).
