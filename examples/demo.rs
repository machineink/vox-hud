//! A spinning field of cubes with the HUD in the top-right corner.
//!
//! F4 opens the debug menu.
//!
//! `cargo run --release --example demo` — press F3 to cycle full / compact / mini / hidden, Space to add load.

use bevy::prelude::*;
use vox_hud::{DebugMenu, DebugMenuPlugin, PerfHudExtras, PerfHudPlugin};

fn main() {
    let mut hud = PerfHudPlugin::default();
    if std::env::var("HUD_MODE").as_deref() == Ok("mini") {
        hud.config.mode = vox_hud::PerfHudMode::Mini;
    }
    if std::env::var("HUD_MODE").as_deref() == Ok("compact") {
        hud.config.mode = vox_hud::PerfHudMode::Compact;
    }
    let mut menu = DebugMenuPlugin::default();
    menu.config.open = std::env::var_os("DEBUG_MENU").is_some();
    App::new()
        .add_plugins((DefaultPlugins, hud, menu))
        .init_resource::<Tweaks>()
        .add_systems(Update, (debug_ui, shot))
        .add_systems(
            Update,
            fake_generation.before(vox_hud::PerfHudSystems::Sample),
        )
        .add_systems(Startup, setup)
        .add_systems(Update, (spin, add_load, fill_hud, fake_network))
        .run();
}

#[derive(Component)]
struct Spin(f32);

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 12.0, 28.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let mesh = meshes.add(Cuboid::new(0.8, 0.8, 0.8));
    for x in -10i32..=10 {
        for z in -10..=10 {
            let material =
                materials.add(Color::hsl(((x + z) * 9).rem_euclid(360) as f32, 0.6, 0.55));
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                Transform::from_xyz(x as f32, 0.0, z as f32),
                Spin(0.5 + ((x * z) as f32).sin().abs()),
            ));
        }
    }
}

fn spin(time: Res<Time>, tweaks: Res<Tweaks>, mut q: Query<(&Spin, &mut Transform)>) {
    for (s, mut t) in &mut q {
        t.rotate_y(s.0 * time.delta_secs() * tweaks.spin);
    }
}

/// Hold Space to burn CPU time, so the graph and lows have something to show.
fn add_load(keys: Res<ButtonInput<KeyCode>>) {
    if keys.pressed(KeyCode::Space) {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(25);
        while std::time::Instant::now() < until {
            std::hint::spin_loop();
        }
    }
}

/// Values only the game knows. Leave out anything you can't measure.
fn fill_hud(mut hud: ResMut<PerfHudExtras>, cubes: Query<(), With<Spin>>) {
    hud.set_setting("cubes", cubes.iter().count().to_string());
    hud.set_setting("UPSCALER", "OFF");
    // A made-up game-side category, to show the RAM breakdown.
    hud.set_ram_category("world data", 24 << 20, Color::srgb(1.0, 0.6, 0.25));
}

/// `FRAME_GEN=1` labels every other frame as generated, to show those rows. Nothing is
/// really generated here.
fn fake_generation(mut generation: ResMut<vox_hud::FrameGeneration>, mut odd: Local<bool>) {
    if std::env::var_os("FRAME_GEN").is_none() {
        return;
    }
    generation.state = vox_hud::FrameGenerationState::Running;
    *odd = !*odd;
    if *odd {
        generation.mark_generated();
    }
}

/// Stand-in netcode so the network rows have data. A real game calls these from its transport.
fn fake_network(time: Res<Time>, mut net: ResMut<vox_hud::NetworkStats>) {
    // ~30 snapshots/s in, ~60 inputs/s out.
    let t = time.elapsed_secs();
    net.record_received(900 + ((t * 7.0).sin() * 300.0) as usize);
    if ((t * 60.0) as u32).is_multiple_of(2) {
        net.record_sent(64);
    }
    net.set_rtt(std::time::Duration::from_millis(
        32 + ((t * 0.7).sin() * 6.0) as u64,
    ));
    net.set_jitter(std::time::Duration::from_millis(3));
    net.set_packet_loss(0.4);
}

#[derive(Resource)]
struct Tweaks {
    spin: f32,
    wireframe: bool,
    shadows: bool,
    tonemap: usize,
    resets: u32,
}

impl Default for Tweaks {
    fn default() -> Self {
        Self {
            spin: 1.0,
            wireframe: false,
            shadows: true,
            tonemap: 2,
            resets: 0,
        }
    }
}

/// The debug menu is immediate mode: declare each widget every frame, bound to your value.
fn debug_ui(
    mut menu: ResMut<DebugMenu>,
    mut t: ResMut<Tweaks>,
    camera: Query<&Transform, With<Camera3d>>,
    mut reset: Local<bool>,
) {
    if *reset {
        *reset = false;
        *t = Tweaks {
            resets: t.resets + 1,
            ..default()
        };
    }
    if let Ok(cam) = camera.single() {
        menu.section("Camera")
            .text(
                "Position",
                format!(
                    "[{:.2}, {:.2}, {:.2}]",
                    cam.translation.x, cam.translation.y, cam.translation.z
                ),
            )
            .text("Forward", format!("{:.2}", cam.forward().as_vec3()));
    }
    menu.section("Settings")
        .slider("Spin speed", &mut t.spin, 0.0..=4.0)
        .checkbox("Wireframe", &mut t.wireframe)
        .select(
            "Tonemapping",
            &mut t.tonemap,
            &["None", "Reinhard", "AgX", "TonyMcMapface"],
        )
        .button("Reset", &mut reset)
        .text("Resets", t.resets);
    menu.section("Lighting").checkbox("Shadows", &mut t.shadows);
}

/// `SHOT=path.png` saves a screenshot after a few seconds and quits (for docs and checks).
fn shot(
    mut commands: Commands,
    time: Res<Time>,
    mut done: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SHOT") else {
        return;
    };
    let t = time.elapsed_secs();
    if t > shot_at() && !*done {
        *done = true;
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(path));
    }
    if t > shot_at() + 2.0 {
        exit.write(AppExit::Success);
    }
}

fn shot_at() -> f32 {
    std::env::var("SHOT_AT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4.0)
}
