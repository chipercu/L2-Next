mod atlas;
pub mod placement;
pub mod renderer;
use bevy::prelude::*;

/// Viewing rig only. Geometry belongs to the loaded project.
pub struct SceneView;

impl Plugin for SceneView {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup);
    }
}

pub fn camera_pose() -> Transform {
    Transform::from_xyz(2.8, 2.4, 4.2).looking_at(Vec3::ZERO, Vec3::Y)
}

fn setup(mut commands: Commands) {
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3., 5., 2.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        // Preview distances are often below the default 5 m first slice.
        // If all local lights end within it, near == far and the logarithmic
        // depth lookup degenerates. Start below the camera near plane.
        bevy::light::cluster::ClusterConfig::FixedZ {
            total: 4096,
            z_slices: 24,
            z_config: bevy::light::cluster::ClusterZConfig {
                first_slice_depth: 0.05,
                ..default()
            },
            dynamic_resizing: true,
        },
        bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
        camera_pose(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_scene_contains_no_geometry() {
        let mut app = App::new();
        app.add_plugins(SceneView);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&Camera3d>().iter(world).count(), 1);
        assert_eq!(world.query::<&Mesh3d>().iter(world).count(), 0);
    }
}
