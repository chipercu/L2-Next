use super::preferences::{self, ButtonText, Close};
use super::{PositionField, Preview, THEME, shortcuts};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::{
    feathers::{
        controls::{FeathersButton, NumberInputValue},
        display::label,
    },
    prelude::*,
    ui_widgets::Activate,
};
use shortcuts::{Action, COMMANDS, Run, Settings};

pub fn install(app: &mut App) {
    app.init_resource::<Settings>()
        .add_observer(execute)
        .add_systems(Update, shortcuts::keyboard)
        .add_plugins(preferences::install);
}

fn execute(
    event: On<Run>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut state: ResMut<Preview>,
    fields: Query<Entity, With<PositionField>>,
    mut settings: ResMut<Settings>,
    mut focus: ResMut<InputFocus>,
    close: Single<Entity, With<Close>>,
) {
    if !settings.accepts(event.0) {
        return;
    }
    match event.0 {
        Action::Settings => {
            settings.open = !settings.open;
            settings.cancel();
            if settings.open {
                focus.set(*close, FocusCause::Navigated);
            } else {
                focus.clear();
            }
        }
        Action::Reload => assets.reload(THEME),
        Action::Rotate => state.angle = (state.angle + 30.) % 360.,
        Action::Color => state.amber = !state.amber,
        Action::Reset => {
            *state = default();
            for id in &fields {
                commands.entity(id).insert(NumberInputValue::F32(0.));
            }
        }
    }
}

pub fn button(action: Action) -> impl Scene {
    bsn! {
        @FeathersButton
        on(move |_:On<Activate>,mut commands:Commands|commands.trigger(Run(action)))
        Children [@label(COMMANDS[action as usize].title) ButtonText(action)]
    }
}
