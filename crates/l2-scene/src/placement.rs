//! Local poses belong to scene instances. Bevy propagates transforms and hierarchy visibility.
use bevy::prelude::*;

#[derive(Component)]
pub struct Placement;
pub fn spawn(commands: &mut Commands, parent: Option<Entity>, local: Transform) -> Entity {
    let mut e = commands.spawn((Placement, local, Visibility::Inherited));
    if let Some(p) = parent {
        e.insert(ChildOf(p));
    }
    e.id()
}
#[test]
fn parent_pose_and_recursive_removal() {
    let mut app = App::new();
    app.add_plugins(TransformPlugin);
    let mut c = app.world_mut().commands();
    let parent = spawn(
        &mut c,
        None,
        Transform::from_xyz(3., 0., 0.).with_scale(Vec3::splat(2.)),
    );
    let child = spawn(&mut c, Some(parent), Transform::from_xyz(1., 0., 0.));
    app.world_mut().flush();
    app.update();
    assert_eq!(
        app.world()
            .get::<GlobalTransform>(child)
            .unwrap()
            .translation(),
        Vec3::X * 5.
    );
    app.world_mut().despawn(parent);
    assert!(app.world().get_entity(child).is_err());
}
