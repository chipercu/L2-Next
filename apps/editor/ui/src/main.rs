use bevy::{
    feathers::{
        FeathersPlugins,
        controls::*,
        dark_theme::create_dark_theme,
        display::{caption, label},
        theme::UiTheme,
    },
    input_focus::tab_navigation::TabGroup,
    prelude::*,
    ui_widgets::{Activate, ValueChange},
};
use bevy_flair::prelude::{ClassList, FlairPlugin, Styled};
use l2_scene::{SampleObject, SampleScene};

fn main() {
    let window = Window {
        title: "L2 Next | Scene Lab".into(),
        fit_canvas_to_parent: true,
        ..default()
    };
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            }),
            FeathersPlugins,
            FlairPlugin,
            SampleScene,
        ))
        .insert_resource(UiTheme(create_dark_theme()))
        .insert_resource(ClearColor(Color::srgb_u8(17, 27, 43)))
        .init_resource::<Preview>()
        .add_systems(Startup, layout.spawn())
        .add_systems(PostStartup, attach_theme)
        .add_systems(Update, reload_theme)
        .add_systems(Update, apply_preview.run_if(resource_changed::<Preview>))
        .run();
}

const THEME: &str = "styles/workspace.css";

#[derive(Component, Default, Clone)]
struct Workspace;

fn attach_theme(
    mut commands: Commands,
    assets: Res<AssetServer>,
    root: Single<Entity, With<Workspace>>,
) {
    commands
        .entity(*root)
        .insert(Styled::new(assets.load(THEME)));
}

fn reload_theme(keys: Res<ButtonInput<KeyCode>>, assets: Res<AssetServer>) {
    if keys.just_pressed(KeyCode::F8) {
        assets.reload(THEME);
    }
}

#[derive(Resource, Default)]
struct Preview {
    x: f32,
    angle: f32,
    amber: bool,
}

#[derive(Component, Clone, Default)]
struct PositionField;

fn apply_preview(
    state: Res<Preview>,
    mut objects: Query<(&mut Transform, &MeshMaterial3d<StandardMaterial>), With<SampleObject>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (mut pose, handle) in &mut objects {
        pose.translation.x = state.x;
        pose.rotation = Quat::from_rotation_y(state.angle.to_radians());
        if let Some(mut mat) = materials.get_mut(&handle.0) {
            mat.base_color = if state.amber {
                Color::srgb_u8(253, 155, 60)
            } else {
                Color::srgb_u8(32, 188, 204)
            };
        }
    }
}

fn layout() -> impl Scene {
    bsn! {
        Node Workspace ClassList::new("workspace")
        TabGroup
        Children [
            Node ClassList::new("toolbar")
            Children [
                Node ClassList::new("brand") Children [@caption("L2 NEXT")]
                --
                @label("Scene Lab")
                --
                @FeathersButton
                on(|_:On<Activate>, mut s:ResMut<Preview>|{s.angle=(s.angle+30.)%360.;})
                Children [@caption("Rotate +30")]
                --
                @FeathersButton
                on(|_:On<Activate>,mut s:ResMut<Preview>,fields:Query<Entity,With<PositionField>>,mut commands:Commands|{
                    *s=default();
                    for id in &fields{commands.entity(id).insert(NumberInputValue::F32(0.));}
                })
                Children [@caption("Reset")]
            ]
            --
            Node ClassList::new("inspector")
            Children [
                Node ClassList::new("heading") Children [@caption("Inspector   /   Cube")]
                --
                @label("Position X    (-2 ... 2)")
                --
                @FeathersNumberInput
                PositionField
                NumberInputValue::F32(0.)
                NumberInputStep(0.1)
                NumberInputPrecision(2)
                HardLimit(NumberInputRange::F32(-2.0..=2.0))
                Node {width:percent(100)}
                on(|change:On<ValueChange<f32>>,mut s:ResMut<Preview>,mut commands:Commands|{
                    if change.value.is_finite(){
                        s.x=change.value.clamp(-2.,2.);
                        commands.entity(change.event_target()).insert(NumberInputValue::F32(s.x));
                    }
                })
                --
                @label("Material   /   Base color")
                --
                @FeathersButton
                on(|_:On<Activate>,mut s:ResMut<Preview>|{s.amber=!s.amber;})
                Children [@caption("Teal  /  Amber")]
            ]
            --
            Node ClassList::new("status")
            Children [@label("LOCAL PREVIEW     /     Temporary changes     /     F8   Reload CSS")]
        ]
    }
}
