use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, l2_scene::SampleScene))
        .run();
}
