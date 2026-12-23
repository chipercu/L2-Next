use super::shortcuts::{Action, Bindings, COMMANDS, Run, Section, Settings};
use bevy::{
    feathers::{
        controls::FeathersButton,
        display::{caption, label},
    },
    input_focus::tab_navigation::TabGroup,
    prelude::*,
    ui_widgets::Activate,
};
use bevy_flair::prelude::ClassList;
#[derive(Component, Clone, Default)]
pub struct Status;
#[derive(Component, Clone, Default)]
pub struct Close;
#[derive(Component, Clone, Default)]
struct Nav(Section);
#[derive(Component, Clone, Default)]
struct OptionText(bool);
#[derive(Component, Clone, Default)]
enum Part {
    #[default]
    Overlay,
    Page(Section),
    Cancel,
}
#[derive(Component, Clone, Default)]
struct Notice;
#[derive(Component, Clone, Default)]
struct ShortcutText(Action);
#[derive(Component, Clone, Default)]
pub struct ButtonText(pub Action);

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

fn nav(section: Section, title: &'static str) -> impl Scene {
    bsn! {
        Node {padding:UiRect::left(px(3))} Nav(section) BackgroundColor(Color::NONE)
        Children [
            @FeathersButton Node {width:percent(100)}
            on(move |_:On<Activate>,mut s:ResMut<Settings>|s.select(section))
            Children [@label(title)]
        ]
    }
}

fn option(hints: bool, title: &'static str) -> impl Scene {
    bsn! {
        Node {align_items:AlignItems::Center,justify_content:JustifyContent::SpaceBetween}
        Children [
            @label(title)
            --
            @FeathersButton Node {width:px(86)}
            on(move |_:On<Activate>,mut s:ResMut<Settings>|{
                if hints{s.appearance.hints^=true;}else{s.appearance.status^=true;}
                s.save_appearance();
            })
            Children [@label("") OptionText(hints)]
        ]
    }
}

pub fn panel() -> impl Scene {
    bsn! {
        Node {display:Display::None} Part::Overlay ClassList::new("shade") ZIndex(20) TabGroup::modal() Pickable::default()
        Children [
            Node ClassList::new("dialog")
            Children [
                Node ClassList::new("dialog-header") Children [@caption("Settings") -- @label("L2 NEXT    /    Editor")]
                --
                Node ClassList::new("dialog-body")
                Children [
                    Node ClassList::new("navigation") Children [
                        @caption("Editor")
                        --
                        @nav(Section::Appearance,"Appearance")
                        --
                        @nav(Section::Keymap,"Keymap")
                    ]
                    --
                    Node ClassList::new("page") Part::Page(Section::Appearance)
                    Children [
                        @caption("Appearance")
                        --
                        @label("Workspace")
                        --
                        @option(true,"Show shortcuts on buttons")
                        --
                        @option(false,"Show status bar")
                    ]
                    --
                    Node ClassList::new("page") Part::Page(Section::Keymap)
                    Children [
                        @caption("Keymap")
                        --
                        @label("Select a shortcut, then press A-Z, 0-9 or F1-F12.")
                        --
                        @label("Modifiers: Ctrl, Alt, Shift, Super")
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
                        Node {column_gap:px(8)}
                        Children [
                            @FeathersButton
                            on(|_:On<Activate>,mut s:ResMut<Settings>|{s.bindings=Bindings::default();s.save();})
                            Children [@label("Restore defaults")]
                            --
                            @FeathersButton Part::Cancel
                            on(|_:On<Activate>,mut s:ResMut<Settings>|s.cancel())
                            Children [@label("Cancel recording")]
                        ]
                    ]
                ]
                --
                Node ClassList::new("dialog-footer")
                Children [
                    @label("") Notice
                    --
                    @FeathersButton Close Node {width:px(84)}
                    on(|_:On<Activate>,mut commands:Commands|commands.trigger(Run(Action::Settings)))
                    Children [@label("Close")]
                ]
            ]
        ]
    }
}

pub fn install(app: &mut App) {
    app.add_systems(PostUpdate, refresh.run_if(resource_changed::<Settings>));
}

fn refresh(
    s: Res<Settings>,
    mut nodes: Query<(&mut Node, Option<&Part>, Has<Status>), Or<(With<Part>, With<Status>)>>,
    mut nav: Query<(&Nav, &mut BackgroundColor)>,
    mut texts: Query<(
        &mut Text,
        Option<&ShortcutText>,
        Option<&ButtonText>,
        Has<Notice>,
        Option<&OptionText>,
    )>,
) {
    for (mut node, part, status) in &mut nodes {
        let visible = match part {
            Some(Part::Overlay) => s.open,
            Some(Part::Page(section)) => s.section == *section,
            Some(Part::Cancel) => s.capture.is_some(),
            None => status && s.appearance.status,
        };
        node.display = if visible {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (tab, mut color) in &mut nav {
        color.0 = if tab.0 == s.section {
            Color::srgb_u8(114, 225, 204)
        } else {
            Color::NONE
        };
    }
    for (mut text, shortcut, button, notice, option) in &mut texts {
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
            text.0 = if key.is_empty() || !s.appearance.hints {
                name.into()
            } else {
                format!("{name}  [{key}]")
            };
        } else if notice {
            text.0 = if s.note.is_empty() {
                "Changes save automatically".into()
            } else {
                s.note.clone()
            };
        } else if let Some(opt) = option {
            let active = if opt.0 {
                s.appearance.hints
            } else {
                s.appearance.status
            };
            text.0 = if active { "On" } else { "Off" }.into();
        }
    }
}
