use bevy::feathers::controls::FeathersTextInput;
use bevy::{input::keyboard::KeyboardInput, input_focus::InputFocus, prelude::*};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Rotate,
    Reset,
    Color,
    Reload,
    Settings,
}

pub struct CommandSpec {
    pub action: Action,
    pub id: &'static str,
    pub title: &'static str,
    default: &'static str,
}

pub const COMMANDS: [CommandSpec; 5] = [
    CommandSpec {
        action: Action::Rotate,
        id: "rotate",
        title: "Rotate +30",
        default: "",
    },
    CommandSpec {
        action: Action::Reset,
        id: "reset",
        title: "Reset",
        default: "",
    },
    CommandSpec {
        action: Action::Color,
        id: "color",
        title: "Teal / Amber",
        default: "",
    },
    CommandSpec {
        action: Action::Reload,
        id: "reload_css",
        title: "Reload CSS",
        default: "F8",
    },
    CommandSpec {
        action: Action::Settings,
        id: "settings",
        title: "Settings",
        default: "",
    },
];

#[derive(Event)]
pub struct Run(pub Action);

#[derive(Clone, PartialEq, Debug)]
pub struct Bindings([String; COMMANDS.len()]);

impl Default for Bindings {
    fn default() -> Self {
        Self(COMMANDS.map(|cmd| cmd.default.to_owned()))
    }
}

impl Bindings {
    pub fn get(&self, a: Action) -> &str {
        &self.0[a as usize]
    }
    fn lookup(&self, key: &str) -> Option<Action> {
        COMMANDS
            .iter()
            .find(|c| !key.is_empty() && self.get(c.action) == key)
            .map(|c| c.action)
    }
    fn assign(&mut self, a: Action, key: String) -> Result<(), &'static str> {
        if let Some(other) = self.lookup(&key).filter(|other| *other != a) {
            return Err(COMMANDS[other as usize].title);
        }
        self.0[a as usize] = key;
        Ok(())
    }
    fn encode(&self) -> String {
        COMMANDS
            .iter()
            .map(|c| format!("{}={}\n", c.id, self.get(c.action)))
            .collect()
    }
    fn decode(data: &str) -> Option<Self> {
        let mut result = Self::default();
        // Clear defaults before restoring so swapping two commands also works.
        for key in &mut result.0 {
            key.clear();
        }
        let mut seen = [false; COMMANDS.len()];
        for line in data.lines() {
            let (id, key) = line.split_once('=')?;
            let c = COMMANDS.iter().find(|c| c.id == id)?;
            if seen[c.action as usize] || (!key.is_empty() && !valid(key)) {
                return None;
            }
            seen[c.action as usize] = true;
            result.assign(c.action, key.into()).ok()?;
        }
        seen.iter().all(|s| *s).then_some(result)
    }
}

fn valid(chord: &str) -> bool {
    let mut base = chord;
    for prefix in ["Ctrl+", "Alt+", "Shift+", "Super+"] {
        base = base.strip_prefix(prefix).unwrap_or(base);
    }
    matches!(base.as_bytes(), [b'A'..=b'Z' | b'0'..=b'9'])
        || matches!(
            base,
            "F1" | "F2" | "F3" | "F4" | "F5" | "F6" | "F7" | "F8" | "F9" | "F10" | "F11" | "F12"
        )
}

fn chord(key: KeyCode, keys: &ButtonInput<KeyCode>) -> Option<String> {
    use KeyCode::*;
    let mut name = String::new();
    for (pair, prefix) in [
        ([ControlLeft, ControlRight], "Ctrl+"),
        ([AltLeft, AltRight], "Alt+"),
        ([ShiftLeft, ShiftRight], "Shift+"),
        ([SuperLeft, SuperRight], "Super+"),
    ] {
        if keys.any_pressed(pair) {
            name.push_str(prefix);
        }
    }
    let code = format!("{key:?}");
    let base = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
        .unwrap_or(&code);
    name.push_str(base);
    valid(&name).then_some(name)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Section {
    Appearance,
    #[default]
    Keymap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Appearance {
    pub hints: bool,
    pub status: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            hints: true,
            status: true,
        }
    }
}
impl Appearance {
    fn decode(data: &str) -> Option<Self> {
        match data.as_bytes() {
            [h @ (b'0' | b'1'), s @ (b'0' | b'1')] => Some(Self {
                hints: *h == b'1',
                status: *s == b'1',
            }),
            _ => None,
        }
    }
    fn encode(self) -> String {
        format!("{}{}", self.hints as u8, self.status as u8)
    }
}
#[derive(Resource)]
pub struct Settings {
    pub bindings: Bindings,
    pub open: bool,
    pub section: Section,
    pub appearance: Appearance,
    pub capture: Option<Action>,
    pub note: String,
}

impl Default for Settings {
    fn default() -> Self {
        let mut s = Self {
            bindings: Bindings::default(),
            open: false,
            section: Section::default(),
            appearance: Appearance::default(),
            capture: None,
            note: String::new(),
        };
        s.appearance = storage::read("appearance")
            .as_deref()
            .and_then(Appearance::decode)
            .unwrap_or_default();
        if let Some(data) = storage::read("shortcuts") {
            if let Some(bindings) = Bindings::decode(&data) {
                s.bindings = bindings
            } else {
                s.note = "Invalid settings. Defaults loaded.".into();
            }
        }
        s
    }
}

impl Settings {
    pub fn select(&mut self, section: Section) {
        self.cancel();
        self.section = section;
    }
    pub fn save_appearance(&mut self) {
        self.note = if storage::write("appearance", &self.appearance.encode()) {
            "Appearance saved"
        } else {
            "Session only: storage unavailable"
        }
        .into();
    }
    pub fn accepts(&self, a: Action) -> bool {
        !self.open || a == Action::Settings
    }

    pub fn save(&mut self) {
        self.capture = None;
        self.note = if storage::write("shortcuts", &self.bindings.encode()) {
            "Shortcuts saved"
        } else {
            "Session only: storage unavailable"
        }
        .into();
    }
    pub fn clear(&mut self, a: Action) {
        self.bindings.assign(a, String::new()).unwrap();
        self.save();
    }
    pub fn cancel(&mut self) {
        self.capture = None;
        self.note.clear();
    }
    fn bind(&mut self, a: Action, key: String) {
        match self.bindings.assign(a, key) {
            Ok(()) => self.save(),
            Err(title) => self.note = format!("Already used by {title}"),
        }
    }
}

pub fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    editors: Query<(), With<FeathersTextInput>>,
    mut settings: ResMut<Settings>,
    mut commands: Commands,
) {
    let editing = focus.get().is_some_and(|id| editors.contains(id));
    for event in events.read() {
        if editing || !event.state.is_pressed() || event.repeat {
            continue;
        }
        let key = event.key_code;
        if key == KeyCode::Escape && settings.open {
            if settings.capture.is_some() {
                settings.cancel();
            } else {
                commands.trigger(Run(Action::Settings));
            }
            continue;
        }
        let Some(combo) = chord(key, &keys) else {
            continue;
        };
        if let Some(target) = settings.capture {
            settings.bind(target, combo);
        } else if let Some(action) = settings
            .bindings
            .lookup(&combo)
            .filter(|a| settings.accepts(*a))
        {
            commands.trigger(Run(action));
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod storage {
    fn key(group: &str) -> String {
        format!("l2-next.{group}.v1")
    }
    fn local() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }
    pub fn read(group: &str) -> Option<String> {
        local()?.get_item(&key(group)).ok()?
    }
    pub fn write(group: &str, s: &str) -> bool {
        local().is_some_and(|db| db.set_item(&key(group), s).is_ok())
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod storage {
    use std::{env, fs, path::PathBuf};
    fn path(group: &str) -> Option<PathBuf> {
        let dir = env::var_os("LOCALAPPDATA")
            .or_else(|| env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))?;
        Some(dir.join("L2Next").join(format!("{group}-v1.txt")))
    }
    pub fn read(group: &str) -> Option<String> {
        fs::read_to_string(path(group)?).ok()
    }
    pub fn write(group: &str, s: &str) -> bool {
        path(group).is_some_and(|p| {
            fs::create_dir_all(p.parent().unwrap())
                .and_then(|_| fs::write(p, s))
                .is_ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_roundtrip_and_modal_scope() {
        for data in ["00", "10", "01", "11"] {
            assert_eq!(Appearance::decode(data).unwrap().encode(), data);
        }
        assert!(Appearance::decode("12").is_none());
        let mut s = Settings {
            open: true,
            section: Section::Keymap,
            capture: Some(Action::Reload),
            bindings: Bindings::default(),
            appearance: Appearance::default(),
            note: "Recording".into(),
        };
        s.select(Section::Appearance);
        assert!(s.capture.is_none() && s.note.is_empty());
        assert!(!s.accepts(Action::Rotate) && s.accepts(Action::Settings));
        s.open = false;
        assert!(s.accepts(Action::Rotate));
    }
    #[test]
    fn conflict_preserves_owner_and_unbinding_survives_restart() {
        let mut b = Bindings::default();
        assert!(b.assign(Action::Reset, "F8".into()).is_err());
        assert_eq!(b.lookup("F8"), Some(Action::Reload));
        b.assign(Action::Reload, String::new()).unwrap();
        b.assign(Action::Reset, "F8".into()).unwrap();
        assert_eq!(Bindings::decode(&b.encode()), Some(b));
    }
    #[test]
    fn modifiers_are_exact_and_settings_are_validated() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::ShiftRight);
        keys.press(KeyCode::ControlLeft);
        assert_eq!(chord(KeyCode::KeyK, &keys).as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(chord(KeyCode::ControlLeft, &keys), None);
        assert!(Bindings::decode(&Bindings::default().encode().replace("F8", "Ctrl+")).is_none());
        for (index, c) in COMMANDS.iter().enumerate() {
            assert_eq!(c.action as usize, index);
        }
    }

    #[test]
    fn focus_and_auto_repeat_do_not_trigger_commands() {
        use bevy::input::{ButtonState, keyboard::Key};
        use bevy::input_focus::FocusCause;
        #[derive(Resource, Default)]
        struct Count(u32);
        let mut app = App::new();
        app.init_resource::<Count>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputFocus>()
            .insert_resource(Settings {
                bindings: Bindings::default(),
                capture: None,
                open: false,
                section: Section::default(),
                appearance: Appearance::default(),
                note: String::new(),
            })
            .add_message::<KeyboardInput>()
            .add_observer(|event: On<Run>, mut count: ResMut<Count>| {
                assert_eq!(event.0, Action::Reload);
                count.0 += 1;
            })
            .add_systems(Update, keyboard);
        let input = KeyboardInput {
            key_code: KeyCode::F8,
            logical_key: Key::F8,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut().write_message(input.clone());
        app.world_mut().write_message(KeyboardInput {
            repeat: true,
            ..input.clone()
        });
        app.update();
        assert_eq!(app.world().resource::<Count>().0, 1);
        let field = app.world_mut().spawn(FeathersTextInput).id();
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(field, FocusCause::Navigated);
        app.world_mut().write_message(input);
        app.update();
        assert_eq!(app.world().resource::<Count>().0, 1);
    }
}
