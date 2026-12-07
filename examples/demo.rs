//! A spinning field of cubes with the HUD in the top-right corner.
//!
//! `cargo run --release --example demo` — press F3 to cycle full / compact / hidden, Space to add load.

use bevy::prelude::*;
use vox_hud::{PerfHudExtras, PerfHudPlugin};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PerfHudPlugin::default()))
        .add_systems(Startup, setup)
        .add_systems(Update, (spin, add_load, fill_hud))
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

fn spin(time: Res<Time>, mut q: Query<(&Spin, &mut Transform)>) {
    for (s, mut t) in &mut q {
        t.rotate_y(s.0 * time.delta_secs());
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
