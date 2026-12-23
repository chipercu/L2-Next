use bevy::{
    feathers::{
        FeathersPlugins, controls::FeathersButton, dark_theme::create_dark_theme, display::caption,
        theme::UiTheme,
    },
    prelude::*,
    ui_widgets::Activate,
};
use l2_scene::{SampleObject, SampleScene};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, FeathersPlugins, SampleScene))
        .insert_resource(UiTheme(create_dark_theme()))
        .add_systems(Startup, toolbar.spawn())
        .run();
}

fn toolbar() -> impl Scene {
    bsn! {
        Node { padding: px(16), align_items: AlignItems::Start }
        Children [
            @FeathersButton
            on(|_: On<Activate>, mut objects: Query<&mut Transform, With<SampleObject>>| {
                for mut pose in &mut objects {
                    pose.rotate_y(std::f32::consts::FRAC_PI_4);
                }
            })
            Children [ @caption("Rotate 45 deg") ]
        ]
    }
}
