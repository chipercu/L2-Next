use super::{PositionField, Preview, THEME, shortcuts};
use bevy::{
    feathers::{
        controls::{FeathersButton, NumberInputValue},
        display::{caption, label},
    },
    prelude::*,
    ui_widgets::Activate,
};
use bevy_flair::prelude::ClassList;
use shortcuts::{Action, Bindings, COMMANDS, Run, Settings};

#[derive(Component, Clone, Default)]
struct Panel;
#[derive(Component, Clone, Default)]
struct Notice;
#[derive(Component, Clone, Default)]
struct ShortcutText(Action);
#[derive(Component, Clone, Default)]
struct ButtonText(Action);

pub fn install(app: &mut App) {
    app.init_resource::<Settings>()
        .add_observer(execute)
        .add_systems(Update, shortcuts::keyboard)
        .add_systems(PostUpdate, refresh.run_if(resource_changed::<Settings>));
}

fn execute(
    event: On<Run>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut state: ResMut<Preview>,
    fields: Query<Entity, With<PositionField>>,
    mut settings: ResMut<Settings>,
) {
    match event.0 {
        Action::Settings => {
            settings.open = !settings.open;
            settings.cancel();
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

fn row(action: Action) -> impl Scene {
    bsn! {
        Node {align_items:AlignItems::Center,column_gap:px(8),width:percent(100)}
        Children [
            Node {width:px(110)} Children [@label(COMMANDS[action as usize].title)]
            --
            @FeathersButton
            Node {flex_grow:1.0}
            on(move |_:On<Activate>,mut s:ResMut<Settings>| {
                s.capture=Some(action);
                s.note="Press a key or combination".into();
            })
            Children [@label("Set") ShortcutText(action)]
            --
            @FeathersButton
            on(move |_:On<Activate>,mut s:ResMut<Settings>|s.clear(action))
            Children [@label("Clear")]
        ]
    }
}

pub fn panel() -> impl Scene {
    bsn! {
        Node {display:Display::None} ClassList::new("shortcuts")
        ZIndex(10)
        Panel
        Children [
            @caption("Keyboard shortcuts")
            --
            @label("Select a binding, then press A-Z, 0-9 or F1-F12.")
            --
            @label("Optional modifiers: Ctrl, Alt, Shift, Super")
            --
            @row(Action::Rotate)
            --
            @row(Action::Reset)
            --
            @row(Action::Color)
            --
            @row(Action::Reload)
            --
            @row(Action::Settings)
            --
            Node {min_height:px(22)} Children [@label("") Notice]
            --
            Node {column_gap:px(10)}
            Children [
                @FeathersButton
                on(|_:On<Activate>,mut s:ResMut<Settings>|s.cancel())
                Children [@label("Cancel")]
                --
                @FeathersButton
                on(|_:On<Activate>,mut s:ResMut<Settings>|{s.bindings=Bindings::default();s.save();})
                Children [@label("Restore defaults")]
                --
                @FeathersButton
                on(|_:On<Activate>,mut commands:Commands|commands.trigger(Run(Action::Settings)))
                Children [@label("Close")]
            ]
        ]
    }
}

fn refresh(
    s: Res<Settings>,
    mut panel: Single<&mut Node, With<Panel>>,
    mut texts: Query<(
        &mut Text,
        Option<&ShortcutText>,
        Option<&ButtonText>,
        Has<Notice>,
    )>,
) {
    panel.display = if s.open { Display::Flex } else { Display::None };
    for (mut text, shortcut, button, notice) in &mut texts {
        if let Some(ShortcutText(a)) = shortcut {
            let key = s.bindings.get(*a);
            text.0 = if s.capture == Some(*a) {
                "Listening..."
            } else if key.is_empty() {
                "Set shortcut"
            } else {
                key
            }
            .into();
        } else if let Some(ButtonText(a)) = button {
            let name = COMMANDS[*a as usize].title;
            let key = s.bindings.get(*a);
            text.0 = if key.is_empty() {
                name.into()
            } else {
                format!("{name}  [{key}]")
            };
        } else if notice {
            text.0 = s.note.clone();
        }
    }
}
