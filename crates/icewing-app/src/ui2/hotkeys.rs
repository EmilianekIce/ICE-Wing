//! Klawisze (D5, krok UI.2): jedna tabela [`BINDINGS`] klawisz -> [`UiCmd`]; z niej korzysta
//! obsługa klawiatury, krok skryptu `Key("...")`, a w UI.6 ściąga sterowania.
//!
//! Klawisze działają, gdy egui nie chce klawiatury (pole tekstu) i okno ma fokus; z `Alt`
//! nie działa żaden (`Alt+Tab`, `AltGr` = `Ctrl+Alt` na polskiej klawiaturze, `Alt`+LPM to
//! wskazywanie). `Tab` jest też klawiszem fokusu egui, więc gdy egui nie chce klawiatury,
//! zdarzenie `Tab` jest zjadane przed przebiegiem egui. Utrata fokusu okna zeruje stan
//! klawiszy w Bevy (`KeyboardFocusLost`), więc po `Alt+Tab` nic nie zostaje wciśnięte.
//!
//! W trybie TTS kamera zajmuje `A` i `Space`. Skróty uzbrojenia ataku i tarczy wymagają
//! wówczas Shift. Skrypty wywołują polecenia gry po nazwach z obu układów.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiInput, PrimaryEguiContext, egui};
use icewing_core::action::Action;
use icewing_core::rules;

use super::card_dock::CardsUi;
use super::console::ConsoleState;
use super::selection::{self, Selected};
use super::widgets::tab_after_key;
use crate::camera::FocusRequest;
use crate::data_update::LayoutSlot;
use crate::data_update::{AppSettings, CameraControls};
use crate::game::{Game, GameCmd, GameInbox};
use crate::hud::undo_state;
use crate::measure::obstacles::Grab;
use crate::table::SelectGameShip;

/// Panel albo ustawienie przełączane klawiszem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// Karta wybranego statku (dziś: panel kart statku, od UI.5: dok).
    Cards,
    /// Dziennik (ustawienie `show_journal`).
    Journal,
    /// Karty po najechaniu na statek (ustawienie `hover_cards`).
    HoverCards,
    /// Podpisy przy modelach na planszy, bez zmiany wyboru pól.
    ShipLabels,
}

/// Polecenie interfejsu z klawisza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiCmd {
    /// Własny statek o numerze zakładki 1..8.
    SelectOwn(u8),
    SelectLayout(LayoutSlot),
    /// Następny (+1) albo poprzedni (-1) własny statek na kolejce.
    CycleOwn(i8),
    Ping,
    /// Przycisk główny zakładki `Fly` (UI.4).
    Primary,
    NextPhase,
    /// Jedno kliknięcie widocznego przycisku Next przeciwnika w grze solo.
    SoloNext,
    /// Uzbrojenie `Attack` wybranego statku (UI.4).
    ArmAttack,
    /// Rozbrojenie, zdjęcie wyboru, menu gry (UI.4/UI.6).
    Cancel,
    Undo,
    Toggle(Panel),
    /// Obrót trzymanej przeszkody na drugą stronę lub kamera na wybrany statek.
    FocusCamera,
    /// Ściąga sterowania (UI.6).
    Help,
}

/// Klawisz z modyfikatorami (bez `Alt`, patrz opis modułu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub key: KeyCode,
    pub ctrl: bool,
    pub shift: bool,
}

/// Wpis tabeli: klawisz, jego nazwa (napis na klawiszu i nazwa w kroku `Key`) i polecenie.
#[derive(Debug, Clone, Copy)]
pub struct Binding {
    pub chord: Chord,
    pub name: &'static str,
    pub cmd: UiCmd,
}

const fn key(key: KeyCode, name: &'static str, cmd: UiCmd) -> Binding {
    Binding {
        chord: Chord {
            key,
            ctrl: false,
            shift: false,
        },
        name,
        cmd,
    }
}

const fn shift(key: KeyCode, name: &'static str, cmd: UiCmd) -> Binding {
    Binding {
        chord: Chord {
            key,
            ctrl: false,
            shift: true,
        },
        name,
        cmd,
    }
}

const fn ctrl(key: KeyCode, name: &'static str, cmd: UiCmd) -> Binding {
    Binding {
        chord: Chord {
            key,
            ctrl: true,
            shift: false,
        },
        name,
        cmd,
    }
}

pub(super) const SOLO_NEXT_KEY: &str = "N";

/// Tabela klawiszy (D5). Jedyne źródło: obsługa, skrypt i ściąga.
pub const BINDINGS: &[Binding] = &[
    key(KeyCode::Digit1, "1", UiCmd::SelectOwn(1)),
    key(KeyCode::Digit2, "2", UiCmd::SelectOwn(2)),
    key(KeyCode::Digit3, "3", UiCmd::SelectOwn(3)),
    key(KeyCode::Digit4, "4", UiCmd::SelectOwn(4)),
    key(KeyCode::Digit5, "5", UiCmd::SelectOwn(5)),
    key(KeyCode::Digit6, "6", UiCmd::SelectOwn(6)),
    key(KeyCode::Digit7, "7", UiCmd::SelectOwn(7)),
    key(KeyCode::Digit8, "8", UiCmd::SelectOwn(8)),
    shift(
        KeyCode::Digit1,
        "Shift+1",
        UiCmd::SelectLayout(LayoutSlot::One),
    ),
    shift(
        KeyCode::Digit2,
        "Shift+2",
        UiCmd::SelectLayout(LayoutSlot::Two),
    ),
    shift(
        KeyCode::Digit3,
        "Shift+3",
        UiCmd::SelectLayout(LayoutSlot::Three),
    ),
    key(KeyCode::Tab, "Tab", UiCmd::Ping),
    key(KeyCode::KeyV, "V", UiCmd::CycleOwn(1)),
    shift(KeyCode::Tab, "Shift+Tab", UiCmd::CycleOwn(-1)),
    key(KeyCode::Space, "Space", UiCmd::Primary),
    key(KeyCode::Enter, "Enter", UiCmd::NextPhase),
    key(KeyCode::NumpadEnter, "NumpadEnter", UiCmd::NextPhase),
    key(KeyCode::KeyN, SOLO_NEXT_KEY, UiCmd::SoloNext),
    key(KeyCode::KeyA, "A", UiCmd::ArmAttack),
    key(KeyCode::Escape, "Esc", UiCmd::Cancel),
    ctrl(KeyCode::KeyZ, "Ctrl+Z", UiCmd::Undo),
    key(KeyCode::KeyC, "C", UiCmd::Toggle(Panel::Cards)),
    key(KeyCode::KeyJ, "J", UiCmd::Toggle(Panel::Journal)),
    key(KeyCode::KeyH, "H", UiCmd::Toggle(Panel::HoverCards)),
    key(KeyCode::KeyL, "L", UiCmd::Toggle(Panel::ShipLabels)),
    key(KeyCode::KeyF, "F", UiCmd::FocusCamera),
    key(KeyCode::F1, "F1", UiCmd::Help),
];

/// Aktualne skróty dla klawiatury, ściągi i przycisków konsoli.
pub fn bindings(mode: CameraControls) -> impl Iterator<Item = Binding> {
    BINDINGS.iter().copied().map(move |b| match (mode, b.cmd) {
        (CameraControls::Tts, UiCmd::Primary) => shift(b.chord.key, "Shift+Space", b.cmd),
        (CameraControls::Tts, UiCmd::ArmAttack) => shift(b.chord.key, "Shift+A", b.cmd),
        _ => b,
    })
}

pub fn hint(mode: CameraControls, cmd: UiCmd) -> &'static str {
    bindings(mode).find(|b| b.cmd == cmd).map_or("", |b| b.name)
}

/// Krok `Key` uruchamia polecenie gry niezależnie od ustawień kamery w profilu.
pub fn cmd_for_name(name: &str) -> Option<UiCmd> {
    bindings(CameraControls::Orbit)
        .chain(bindings(CameraControls::Tts))
        .find(|b| b.name.eq_ignore_ascii_case(name.trim()))
        .map(|b| b.cmd)
}

/// Polecenia z klawiszy i skryptu do wykonania w tej klatce.
#[derive(Resource, Debug, Default)]
pub struct UiCmds(pub Vec<UiCmd>);

impl UiCmds {
    /// Po chwyceniu żetonu i przed jego upuszczeniem, także w tej samej klatce.
    /// Korzystamy z przefiltrowanych poleceń, więc pisanie na czacie nie odwróci żetonu.
    pub fn obstacle_keys(&mut self, grab: &mut Grab) {
        self.0.retain(|cmd| {
            if *cmd == UiCmd::FocusCamera {
                grab.flip();
                return false;
            }
            true
        });
    }
}

/// Klawiatura -> polecenia.
pub fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    egui_input: Res<EguiWantsInput>,
    settings: Res<AppSettings>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut cmds: ResMut<UiCmds>,
) {
    if egui_input.wants_keyboard_input() || window.single().is_ok_and(|w| !w.focused) {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
        return;
    }
    for b in bindings(settings.camera_controls) {
        if keys.just_pressed(b.chord.key) && b.chord.ctrl == ctrl && b.chord.shift == shift {
            cmds.0.push(b.cmd);
        }
    }
}

/// W grze `Tab` nie przesuwa fokusu egui, gdy egui nie chce klawiatury (inaczej pierwszy `Tab` dałby
/// fokus pierwszemu przyciskowi i kolejne klawisze przestałyby działać).
pub fn eat_tab(
    game: Res<Game>,
    overlays: Res<super::game_menu::Overlays>,
    egui_input: Res<EguiWantsInput>,
    mut inputs: Query<&mut EguiInput, With<PrimaryEguiContext>>,
) {
    if game.session.is_none() || overlays.tutorial.is_open() || egui_input.wants_keyboard_input() {
        return;
    }
    for mut input in &mut inputs {
        input.0.events.retain(|e| {
            !matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Tab,
                    ..
                }
            )
        });
    }
}

/// Wykonanie poleceń (po krokach skryptu tej klatki, przed obsługą skrzynki gry w następnej).
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn apply_cmds(
    mut cmds: ResMut<UiCmds>,
    mut game: ResMut<Game>,
    mut inbox: ResMut<GameInbox>,
    selected: Res<Selected>,
    mut select: ResMut<SelectGameShip>,
    mut console: ResMut<ConsoleState>,
    mut cards: ResMut<CardsUi>,
    mut settings: ResMut<AppSettings>,
    mut focus: ResMut<FocusRequest>,
    hit: Option<Res<crate::table::ShipHit>>,
) {
    if cmds.0.is_empty() {
        return;
    }
    let manual = crate::manual::active(&game);
    if !manual && game.session.is_some() && (console.scenario.is_some() || console.tallon.is_some())
    {
        // Okno wyboru ma pierwszeństwo przed skrótami stołu.
        cmds.0.clear();
        return;
    }
    for cmd in std::mem::take(&mut cmds.0) {
        match cmd {
            UiCmd::Ping => {
                if let Some((x, y)) = hit.as_ref().and_then(|h| h.ping()) {
                    inbox
                        .0
                        .push(GameCmd::Signal(icewing_core::signal::Signal::Spot { x, y }));
                }
            }
            UiCmd::Undo if manual => {
                if crate::manual::editing(&game) {
                    inbox
                        .0
                        .push(GameCmd::Manual(icewing_net::ManualCommand::Undo));
                }
            }
            UiCmd::Cancel if manual => crate::manual::cancel(&mut game),
            UiCmd::NextPhase | UiCmd::Primary | UiCmd::ArmAttack if manual => {}
            UiCmd::CycleOwn(dir) if manual => {
                let st = crate::manual::state(&game);
                let order: Vec<_> = icewing_core::PlayerId::ALL
                    .into_iter()
                    .flat_map(|p| selection::own_tab_order(st, p))
                    .collect();
                let now = selection::current_ship(&select, *selected);
                if let Some(id) = selection::cycle_own(&order, &[], now, dir, true) {
                    selection::select_ship(id, &mut select);
                }
            }
            UiCmd::Toggle(Panel::Cards) => {
                if crate::mobile::touch_ui() {
                    cards.panel_open = !cards.panel_open;
                } else {
                    settings.layout.hide_cards = !settings.layout.hide_cards;
                }
            }
            UiCmd::Toggle(Panel::Journal) => settings.show_journal = !settings.show_journal,
            UiCmd::Toggle(Panel::HoverCards) => settings.hover_cards = !settings.hover_cards,
            UiCmd::Toggle(Panel::ShipLabels) => {
                settings.ship_labels.enabled = !settings.ship_labels.enabled;
            }
            UiCmd::SelectLayout(slot) => {
                if !crate::mobile::touch_ui() {
                    settings.select_layout(slot);
                }
            }
            UiCmd::SelectOwn(n) => {
                let Some(s) = game.session.as_ref() else {
                    continue;
                };
                let order = selection::own_tab_order(s.state(), s.me());
                if let Some(i) = tab_after_key(None, order.len(), Some(n), 0) {
                    selection::select_ship(order[i], &mut select);
                }
            }
            UiCmd::CycleOwn(dir) => {
                let Some(s) = game.session.as_ref() else {
                    continue;
                };
                let now = selection::current_ship(&select, *selected);
                if let Some(id) = selection::tab_target(s.state(), s.me(), now, dir) {
                    selection::select_ship(id, &mut select);
                }
            }
            UiCmd::NextPhase => {
                // Jak przycisk `Next phase`: tylko gdy zasady pozwalają; przy propozycji
                // w drodze nic (podwójny `Enter` nie przeskoczy dwóch faz).
                if let Some(s) = game.session.as_ref()
                    && s.pending_proposals() == 0
                    && s.can_confirm_phase().is_ok()
                    && (!s.is_live_game()
                        || (s.is_live()
                            && !s.phase_ready(s.me())
                            && rules::validate_live(s.state(), s.me(), &Action::NextPhase).is_ok()))
                {
                    inbox.0.push(GameCmd::Propose(Action::NextPhase));
                }
            }
            UiCmd::SoloNext => {
                if let Some(s) = &game.session
                    && !game.practice
                    && !s.clock_paused()
                    && let Some(ai) = &game.solo
                    && ai.prompt(s.state().seq) == Some(crate::game::solo::Prompt::Manual)
                {
                    inbox.0.push(GameCmd::SoloNext {
                        game_id: s.state().game_id,
                        seq: s.state().seq,
                    });
                }
            }
            UiCmd::Undo => {
                if let Some(s) = game.session.as_ref()
                    && undo_state(
                        s,
                        game.bot
                            .as_ref()
                            .filter(|_| game.solo.is_some() && !game.practice),
                        &game.names,
                    )
                    .1
                    .is_none()
                {
                    inbox.0.push(GameCmd::Propose(Action::Undo));
                }
            }
            // Konsola statku (UI.4): obsługa tam, gdzie jest stan wyboru i tarczy.
            UiCmd::Primary | UiCmd::ArmAttack | UiCmd::Cancel => console.keys.push(cmd),
            // Kamera na wybrany statek (UI.7); bez wyboru nic.
            UiCmd::FocusCamera => {
                focus.0 = selection::current_ship(&select, *selected);
            }
            // Ściąga (UI.6): obsługa w `game_menu.rs`.
            UiCmd::Help => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_shortcut_only_toggles_local_visibility_in_either_camera_mode() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<EguiWantsInput>()
            .init_resource::<AppSettings>()
            .init_resource::<Game>()
            .init_resource::<GameInbox>()
            .init_resource::<UiCmds>()
            .init_resource::<Selected>()
            .init_resource::<SelectGameShip>()
            .init_resource::<ConsoleState>()
            .init_resource::<CardsUi>()
            .init_resource::<FocusRequest>()
            .add_systems(Update, (read_keys, apply_cmds).chain());
        for mode in [CameraControls::Orbit, CameraControls::Tts] {
            let mut s = app.world_mut().resource_mut::<AppSettings>();
            s.camera_controls = mode;
            s.ship_labels.shields = false;
            let initial = s.clone();
            for (modifier, enabled) in [
                (Some(KeyCode::AltLeft), true),
                (Some(KeyCode::ControlLeft), true),
                (Some(KeyCode::ShiftLeft), true),
                (None, false),
                (None, true),
            ] {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                if let Some(key) = modifier {
                    keys.press(key);
                }
                keys.press(KeyCode::KeyL);
                app.update();
                let mut expected = initial.clone();
                expected.ship_labels.enabled = enabled;
                assert_eq!(app.world().resource::<AppSettings>(), &expected);
                assert!(app.world().resource::<GameInbox>().0.is_empty());
            }
        }
    }

    #[test]
    fn names_are_unique_and_found() {
        for (i, a) in BINDINGS.iter().enumerate() {
            for b in &BINDINGS[i + 1..] {
                assert!(!a.name.eq_ignore_ascii_case(b.name), "{}", a.name);
                assert_ne!(a.chord, b.chord, "{} / {}", a.name, b.name);
            }
            assert_eq!(cmd_for_name(a.name), Some(a.cmd));
        }
        assert_eq!(cmd_for_name("tab"), Some(UiCmd::Ping));
        assert_eq!(cmd_for_name("shift+tab"), Some(UiCmd::CycleOwn(-1)));
        assert_eq!(cmd_for_name("ctrl+z"), Some(UiCmd::Undo));
        assert_eq!(cmd_for_name("n"), Some(UiCmd::SoloNext));
        assert_eq!(cmd_for_name("l"), Some(UiCmd::Toggle(Panel::ShipLabels)));
        assert_eq!(
            cmd_for_name("shift+2"),
            Some(UiCmd::SelectLayout(LayoutSlot::Two))
        );
        assert_eq!(cmd_for_name("2"), Some(UiCmd::SelectOwn(2)));
        assert_eq!(cmd_for_name("9"), None);
        assert_eq!(cmd_for_name("Z"), None);
    }

    #[test]
    fn tts_reserves_pan_and_reset_without_changing_script_commands() {
        for (cmd, orbit, tts) in [
            (UiCmd::Primary, "Space", "Shift+Space"),
            (UiCmd::ArmAttack, "A", "Shift+A"),
        ] {
            assert_eq!(hint(CameraControls::Orbit, cmd), orbit);
            assert_eq!(hint(CameraControls::Tts, cmd), tts);
            assert_eq!(cmd_for_name(orbit), Some(cmd));
            assert_eq!(cmd_for_name(tts), Some(cmd));
        }
        for b in bindings(CameraControls::Tts) {
            if matches!(b.chord.key, KeyCode::Space | KeyCode::KeyA) {
                assert!(b.chord.shift);
            }
        }
    }

    #[test]
    fn table_covers_d5() {
        let has = |c: UiCmd| BINDINGS.iter().any(|b| b.cmd == c);
        for n in 1..=8 {
            assert!(has(UiCmd::SelectOwn(n)));
        }
        for c in [
            UiCmd::CycleOwn(1),
            UiCmd::CycleOwn(-1),
            UiCmd::Primary,
            UiCmd::NextPhase,
            UiCmd::SoloNext,
            UiCmd::ArmAttack,
            UiCmd::Cancel,
            UiCmd::Undo,
            UiCmd::Toggle(Panel::Cards),
            UiCmd::Toggle(Panel::Journal),
            UiCmd::Toggle(Panel::HoverCards),
            UiCmd::Toggle(Panel::ShipLabels),
            UiCmd::FocusCamera,
            UiCmd::Help,
        ] {
            assert!(has(c), "{c:?}");
        }
    }
}
