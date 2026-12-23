use bevy::prelude::*;

pub struct SampleScene;

#[derive(Component)]
pub struct SampleObject;

impl Plugin for SampleScene {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup);
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        SampleObject,
        Mesh3d(meshes.add(Cuboid::new(1.4, 1.4, 1.4))),
        MeshMaterial3d(materials.add(Color::srgb(0.1, 0.62, 0.75))),
        Transform::from_xyz(0., 0.7, 0.),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(8., 0.1, 6.))),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.24, 0.32))),
        Transform::from_xyz(0., -0.05, 0.),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3., 5., 2.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::Reinhard,
        Transform::from_xyz(4., 4., 7.).looking_at(Vec3::Y * 0.5, Vec3::Y),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_apps_get_one_editable_object_and_one_camera() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(SampleScene);
        app.update();
        app.update();
        let world = app.world_mut();
        let mut objects = world.query_filtered::<&Transform, With<SampleObject>>();
        assert_eq!(objects.single(world).unwrap().translation, Vec3::Y * 0.7);
        assert_eq!(world.query::<&Camera3d>().iter(world).count(), 1);
        assert_eq!(world.query::<&Mesh3d>().iter(world).count(), 2);
    }
}
