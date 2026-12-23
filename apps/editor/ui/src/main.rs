mod actions;
mod preferences;
mod shortcuts;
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
    ui_widgets::ValueChange,
};
use bevy_flair::prelude::{ClassList, FlairPlugin, Styled};
use l2_scene::{SampleObject, SampleScene};
use shortcuts::Action;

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
        .add_plugins(actions::install)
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
            @toolbar()
            --
            Node {flex_grow:1.0,justify_content:JustifyContent::FlexEnd,align_items:AlignItems::Center} Children [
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
                    @actions::button(Action::Color)
                ]
            ]
            --
            @preferences::panel()
            --
            Node preferences::Status ClassList::new("status")
            Children [@label("LOCAL PREVIEW     /     Temporary changes")]
        ]
    }
}

fn toolbar() -> impl Scene {
    bsn! {
        Node ClassList::new("toolbar")
        Children [
            Node ClassList::new("brand") Children [@caption("L2 NEXT")]
            --
            Node ClassList::new("tools") Children [
                @label("Scene")
                --
                @actions::button(Action::Rotate)
                --
                @actions::button(Action::Reset)
            ]
            --
            Node {flex_grow:1.0}
            --
            Node ClassList::new("tools") Children [
                @actions::button(Action::Reload)
                --
                @actions::button(Action::Settings)
            ]
        ]
    }
}
