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
            SampleScene,
        ))
        .insert_resource(UiTheme(create_dark_theme()))
        .insert_resource(ClearColor(Color::srgb_u8(17, 27, 43)))
        .init_resource::<Preview>()
        .add_systems(Startup, layout.spawn())
        .add_systems(Update, apply_preview.run_if(resource_changed::<Preview>))
        .run();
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
        Node { width:percent(100), height:percent(100),flex_direction:FlexDirection::Column,justify_content:JustifyContent::SpaceBetween }
        TabGroup
        Children [
            Node {padding:UiRect::axes(px(20),px(12)),column_gap:px(18),align_items:AlignItems::Center}
            BackgroundColor(Color::srgb_u8(24,33,47))
            Children [
                @label("L2 NEXT    /    SCENE LAB")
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
            Node {align_self:AlignSelf::End,margin:px(18),padding:px(18),width:px(218),flex_direction:FlexDirection::Column,row_gap:px(14)}
            BackgroundColor(Color::srgb_u8(33,43,60))
            Children [
                @label("INSPECTOR   /   Cube")
                --
                @caption("Position X    (-2 ... 2)")
                --
                @FeathersNumberInput
                PositionField
                NumberInputValue::F32(0.)
                NumberInputStep(0.1)
                NumberInputPrecision(2)
                HardLimit(NumberInputRange::F32(-2.0..=2.0))
                Node {width:px(180)}
                on(|change:On<ValueChange<f32>>,mut s:ResMut<Preview>,mut commands:Commands|{
                    if change.value.is_finite(){
                        s.x=change.value.clamp(-2.,2.);
                        commands.entity(change.event_target()).insert(NumberInputValue::F32(s.x));
                    }
                })
                --
                @caption("Material   /   Base color")
                --
                @FeathersButton
                on(|_:On<Activate>,mut s:ResMut<Preview>|{s.amber=!s.amber;})
                Children [@caption("Teal  /  Amber")]
            ]
            --
            Node {padding:UiRect::axes(px(20),px(10))}
            BackgroundColor(Color::srgb_u8(24,33,47))
            Children [@caption("LOCAL PREVIEW     /     Changes are temporary")]
        ]
    }
}
