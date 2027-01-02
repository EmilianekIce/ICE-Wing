//! Teksty interfejsu (angielski; wersja polska później, tylko w tym module).

use icewing_core::action::{AbilityOp, Action, ActionError, Event, ShipAction};
use icewing_core::geometry::obstacle::ObstacleKind;
use icewing_core::geometry::{
    ActionMove, BaseSize, Bearing, Direction, Maneuver, MoveKind, ObjectId, PART_MAX, Slant,
};
use icewing_core::rules::{
    AttackDice, DiceNote, ModDenied, Replaced, RuleError, TurretFacing, Weapon,
};
use icewing_core::signal::CardSlot;
use icewing_core::squad::{Difficulty, ShipCard};
use icewing_core::state::{
    ActionKind, Counter, DamageCard, Dial, DieColor, DieFace, GameState, ModSource, Phase,
    PlayerId, RollSpec, Token, UndoEntry, UndoOp,
};
use icewing_net::LinkState;

// --- Ekran startowy, dołączanie, stany puste (krok UI.6) --------------------------------------

pub const APP_TITLE: &str = "ICE-Wing";
pub const PLAY_PUBLIC: &str = "Play Public";
pub const PLAY_PRIVATE: &str = "Play Private";
pub const PLAY_BOT: &str = "Play with a bot";
pub const HISTORY: &str = "History";
/// Wartość domyślna przed wyborem nicku.
pub const NAME_HINT: &str = "Player";
/// Najwięcej znaków nazwy gracza (własnej i cudzej przy wyświetlaniu).
pub const NAME_MAX: usize = 24;
pub const NAME_FIRST_TITLE: &str = "Welcome. What's your name?";
pub const NAME_FIRST_HINT: &str =
    "Your opponent sees this name. You can change it later in Settings.";
pub const NAME_CONFIRM: &str = "Continue";
pub const NAME_PLAYING_AS: &str = "Playing as";

/// Nazwa do wyświetlenia: bez białych znaków na brzegach, do [`NAME_MAX`] znaków (nazwa
/// przeciwnika jest tekstem obcym).
pub fn clip_name(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c,
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' |
                '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{feff}')
        })
        .take(NAME_MAX)
        .collect::<String>()
        .trim()
        .to_owned()
}
pub const HOST_GAME: &str = "Host a game";
pub const HOST_GAME_HINT: &str = "Set up the table and send your opponent an invite code.";
pub const JOIN_GAME: &str = "Join a game";
pub const JOIN_GAME_HINT: &str = "Paste the code your opponent sent.";
pub const INVITE_CODE_HINT: &str = "Invite code";
pub const PASTE: &str = "Paste";
pub const CONTINUE: &str = "Continue";
pub const SETTINGS: &str = "Settings";
pub const TUTORIAL: &str = "Tutorial";
pub const LAN_ONLY: &str = "Local network only (no relay servers)";
pub const BAD_INVITE: &str = "Invalid code. Paste the full invitation.";
pub const EMPTY_CLIPBOARD: &str = "The clipboard has no text.";
pub const START_FAILED: &str = "Could not start the game";
pub const JOIN_FAILED: &str = "Could not join the game";
pub const START_FAILED_BODY: &str =
    "Something went wrong while starting the network. Check your connection and try again.";
pub const ERROR_DETAILS: &str = "Details";
pub const BACK: &str = "Back";
pub const JOINING: &str = "Joining the game";
pub const CONNECTING: &str = "Connecting to your opponent...";
pub const NO_PACK_TITLE: &str = "Card pack not found";
pub const NO_PACK_BODY: &str = "ICE-Wing needs its card and model pack to play with your squads. \
                                Put the pack folder next to the program or start it with \
                                --pack <folder>.";
pub const NO_PACK_ADVANCED: &str =
    "Enable Diagnostics in Settings for a test table without card data.";
pub const INVITE_TITLE: &str = "Invite your opponent";
pub const INVITE_BODY: &str =
    "Send them the invite code. They choose Join a game and paste it there.";
pub const PREPARING_INVITE: &str = "Preparing the invite code...";
pub const WAITING_FOR_OPPONENT: &str = "Waiting for your opponent...";
pub const IMPORT_CARD_TITLE: &str = "Import your squad";
pub const IMPORT_CARD_BODY: &str =
    "Paste a YASB squad link or an XWS export from YASB or Launch Bay Next.";
pub const IMPORT_SQUAD_SHORT: &str = "Import squad";

/// Wiersz zapisu na liście `Continue`: runda i frakcje (albo rozstawienie bez eskadr).
pub fn save_line(round: u16, phase: Phase, factions: [Option<&str>; 2]) -> String {
    let when = match phase {
        Phase::Setup => "Setup".to_string(),
        _ => format!("Round {round}"),
    };
    let side = |f: Option<&str>| f.map_or("no squad", faction).to_string();
    match factions {
        [None, None] => format!("{when} \u{b7} no squads yet"),
        [a, b] => format!("{when} \u{b7} {} vs {}", side(a), side(b)),
    }
}

/// Wiek zapisu po ludzku.
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

// --- Menu gry, ustawienia, ściąga sterowania (krok UI.6) -------------------------------------

pub const HOST: &str = "Host";
pub const GUEST: &str = "Guest";
pub const RESUME: &str = "Resume";
pub const CONTROLS: &str = "Controls";
pub const DONATE: &str = "Donate";
pub const DONATE_URL: &str = "https://ko-fi.com/emilianice";
pub const GO_OFFLINE: &str = "Go offline";
pub const GO_ONLINE: &str = "Go online";
pub const LEAVE: &str = "Leave game";
pub const LEAVE_CONFIRM: &str = "Leave this game and return to the main menu?";
pub const DIAGNOSTICS: &str = "Diagnostics";
pub const ADD_TEST_SHIP: &str = "Place test ship";
pub const SETTINGS_INTERFACE: &str = "Interface";
pub const SETTINGS_GRAPHICS: &str = "Graphics";
pub const SETTINGS_DATA: &str = "Updates and card data";
#[cfg(feature = "self-update")]
pub const AUTO_UPDATE_APP: &str = "Automatically update ICE-Wing at startup";
#[cfg(feature = "self-update")]
pub const AUTO_UPDATE_APP_HINT: &str = "Install signed releases from GitHub before play. \
    ICE-Wing restarts automatically after installation. This setting applies from the next launch.";
#[cfg(feature = "self-update")]
pub const WAIT_FOR_UPDATE: &str = "Wait for ICE-Wing to finish checking for updates.";
#[cfg(feature = "self-update")]
pub const QUIT_APP: &str = "Quit ICE-Wing";
#[cfg(feature = "self-update")]
pub fn app_update_status(update: &crate::app_update::Status) -> String {
    use crate::app_update::Status;
    let version = format!(
        "ICE-Wing {} · protocol {}",
        icewing_net::APP_VERSION,
        icewing_net::PROTO_VERSION
    );
    match update {
        Status::Off => version,
        Status::Checking => format!("{version} · Checking for updates…"),
        Status::Current => format!("{version} · Up to date"),
        Status::Downloading {
            version: next,
            percent: 100,
        } => format!("{version} · Installing {next}…"),
        Status::Downloading {
            version: next,
            percent,
        } => format!("{version} · Downloading {next} · {percent}%"),
        Status::Installed(next) => format!("{version} · Restarting with {next}…"),
        Status::RestartFailed { .. } => format!("{version} · Restart required"),
        Status::Failed(_) => format!("{version} · Update unavailable"),
    }
}
#[cfg(feature = "self-update")]
pub fn app_update_popup(update: &crate::app_update::Status) -> Option<(String, String)> {
    use crate::app_update::Status;
    let current = env!("CARGO_PKG_VERSION");
    match update {
        Status::Downloading { version, percent } => {
            let action = if *percent == 100 {
                "Installing"
            } else {
                "Downloading"
            };
            Some((
                format!("{action} ICE-Wing {version}"),
                "Keep ICE-Wing open. The game will restart automatically after installation."
                    .into(),
            ))
        }
        Status::Installed(next) => Some((
            format!("Restarting ICE-Wing {next}…"),
            "The update is installed. ICE-Wing will reopen automatically.".into(),
        )),
        Status::RestartFailed { version, error } => Some((
            "Restart required".into(),
            format!(
                "ICE-Wing {version} was installed but could not start automatically. Quit and reopen ICE-Wing to play.\n{error}"
            ),
        )),
        Status::Failed(error) => Some((
            "Update unavailable".into(),
            format!("{error}\nYou can keep playing on version {current}."),
        )),
        _ => None,
    }
}
pub const SETTINGS_ADVANCED: &str = "Technical settings";
pub const SET_NAME: &str = "Your name";
pub const SET_NAME_HINT: &str = "Shown to your opponent; applies from the next game.";
pub const SET_JOURNAL: &str = "Show journal";
pub const SET_JOURNAL_HINT: &str = "Show game events and colored chat messages together (J).";
pub const SET_HOVER: &str = "Show cards on ship hover";
pub const SET_HOVER_HINT: &str = "Hovering a ship on the table shows its cards (H).";
pub const SET_SHIP_LABELS: &str = "Ship labels";
pub const SET_SHIP_LABELS_HINT: &str =
    "Show details beside ships on the table. Hiding labels keeps your choice of details.";
pub const SET_ANIMATIONS: &str = "Animations";
pub const SET_ANIMATIONS_HINT: &str =
    "Fly ships without pegs, add 3D terrain and animate combat, camera and menus.";
pub const SETTINGS_AUDIO: &str = "Sound";
pub const SET_MASTER_AUDIO: &str = "Master volume";
pub const SET_TABLE_AUDIO: &str = "Ships and combat";
pub const SET_BOMB_AUDIO: &str = "Bombs and mines";
pub const SET_DICE_AUDIO: &str = "Dice rolls";
pub const SET_TOKEN_AUDIO: &str = "Tokens and locks";
pub const SET_UI_AUDIO: &str = "Interface";
pub const SET_TEST_AUDIO: &str = "Test";
pub const SET_VOLUME_HINT: &str = "Set to 0% to mute.";
pub const SET_AUTO_NEXT: &str = "Next ship after setting a dial";
pub const SET_AUTO_NEXT_HINT: &str =
    "In the Planning phase the selection moves to your next ship without a dial.";
pub const SET_SCALE: &str = "Interface scale";
pub const AUTO: &str = "Auto";
pub const SET_QUALITY: &str = "Quality";
pub const QUALITY_LOW: &str = "Low";
pub const QUALITY_HIGH: &str = "High";
pub const SET_SHADOWS: &str = "Shadows";
pub const SET_REFLECTIONS: &str = "Reflections and gloss";
pub const SET_BLOOM: &str = "Glow";
pub const SET_SSAO: &str = "Ambient occlusion";
pub const SET_SSAO_HINT: &str = "Darkens creases and contact points. Replaces MSAA edge smoothing with SMAA, so edges and \
     textures get slightly softer. Off unless you turn it on.";
pub const QUALITY_POTATO: &str = "Potato";
pub const QUALITY_MEDIUM: &str = "Medium";
#[cfg(target_arch = "wasm32")]
pub const SET_QUALITY_HINT: &str = "Auto adjusts to your frame rate. High uses desktop detail, sharp shadows and glow where supported. \
     Medium keeps shadows, reflections and smooth edges. Low skips edge smoothing. Potato simplifies the scene further. \
     A manual quality stays fixed.";
#[cfg(not(target_arch = "wasm32"))]
pub const SET_QUALITY_HINT: &str = "Potato: everything off, for the weakest graphics. Low: no \
     shadows or reflections. Medium: shadows and reflections. High: sharper shadows, larger mat \
     texture and glow. Auto: High on a dedicated graphics card, Medium on integrated graphics.";
pub const SETTINGS_LIGHT: &str = "Lighting";
pub const SET_SUN: &str = "Sun strength";
pub const SET_SUN_HINT: &str =
    "Brighter sun also means darker, crisper shadows (the fill light drops a little).";
pub const SET_FILL: &str = "Shadow fill";
pub const SET_FILL_HINT: &str = "Light in the shadows. Lower = deeper shadows.";
pub const SET_SUN_HEIGHT: &str = "Sun height";
pub const SET_SUN_HEIGHT_HINT: &str = "Lower sun = longer shadows.";
pub const SET_SUN_DIR_HINT: &str = "Click or drag around the mat to move the sun. Your side of the table is at the bottom. \
     Only you see your lighting.";
pub const RESET_LIGHT: &str = "Reset";
pub const SETTINGS_DICE: &str = "Dice";
pub const SET_DICE_ATTACK: &str = "Attack dice";
pub const SET_DICE_DEFENSE: &str = "Defense dice";
pub const SET_DICE_HINT: &str = "Dice styles from the TTS mod. Only you see your choice.";

/// Nazwa typu kości 3D w ustawieniach (atak: `red`).
pub fn dice_skin(skin: crate::data_update::DiceSkin, red: bool) -> &'static str {
    use crate::data_update::DiceSkin::*;
    match (skin, red) {
        (Standard, true) => "Red",
        (Standard, false) => "Green",
        (Black, _) => "Black",
        (White, _) => "White",
        (Metal, true) => "Gold",
        (Metal, false) => "Silver",
        (Marbled, _) => "Marbled",
        (Glitter, _) => "Glitter",
        (Crystal, _) => "Crystal (glitter model)",
    }
}
pub const SET_MAT: &str = "Mat";
pub const SET_HOST_MAT: &str = "Host's mat";
pub const SET_MAT_HINT: &str =
    "Both players see the host's mat. Joining a game keeps your own preference for later.";
pub const MAT_MISSING_LABEL: &str = "Unavailable · using default";
pub const MAT_STARS_LABEL: &str = "Plain stars";
pub const MAT_DEFAULT_LABEL: &str = "Default";
/// Grupy listy mat: grafika o boku co najmniej 2048 px i pozostałe.
pub const MAT_GROUP_HIGH: &str = "High resolution";
pub const MAT_GROUP_STANDARD: &str = "Standard";
/// Przełącznik grafiki: wartość z jakości, włączony, wyłączony.
pub const FROM_QUALITY: &str = "Preset";
pub const ON: &str = "On";
pub const OFF: &str = "Off";
pub const SET_ADVANCED: &str = "Diagnostics and network";
pub const SET_ADVANCED_HINT: &str = "Show FPS, connection details, local network options and card data versions. Game rules stay the same.";
pub const CLOSE: &str = "Close";
pub const HELP_KEYS: &str = "Keys";
pub const HELP_MOUSE: &str = "Mouse and camera";
pub const SET_CAMERA: &str = "Camera controls";
pub const SET_CAMERA_HINT: &str = "TTS uses WASD to pan and Space to reset the view. Orbit restores the original mouse controls and shortcuts. Press F1 for the current keys.";
pub const TTS_HELP: [(&str, &str); 3] = [
    ("W A S D", "Pan the camera"),
    ("Z / middle click", "Zoom to the pointer or return"),
    ("Space", "Reset the view to your side"),
];
/// Mysz i klawisze spoza tabeli `ui2::hotkeys::BINDINGS` (kamera, przeciąganie, wskazywanie).
pub const MOUSE_HELP: [(&str, &str); 11] = [
    ("Left click", "Select a ship"),
    (
        "Shift + left click",
        "Attack along the obstructed line if the shortest lines tie",
    ),
    (
        "Left drag",
        "Move a ship or adjust the most recent obstacle during setup",
    ),
    (
        "Shift + drag",
        "Move a ship without snapping to a row or a 20 mm gap",
    ),
    ("Right click", "Read a card in the card panel"),
    (
        "Left click a card",
        "Use an ability. In Queue mode, an ability that cannot fire yet will wait.",
    ),
    ("Right drag", "Orbit the camera"),
    ("Middle drag", "Pan the camera"),
    ("Wheel", "Zoom"),
    ("T", "Top view"),
    (
        "Alt + left click",
        "Point at a spot, ship or card (drag ship to ship: arrow)",
    ),
];
pub const KEY_SELECT_OWN: &str = "Select your ship (in initiative order)";
pub const KEY_NEXT_SHIP: &str = "Next ship to act";
pub const KEY_PREV_SHIP: &str = "Previous ship to act";
pub const KEY_PRIMARY: &str = "Reveal, then execute the dial";
pub const KEY_NEXT_PHASE: &str = "Next phase";
pub const KEY_ATTACK: &str = "Attack, then click the target";
pub const KEY_CANCEL: &str = "Cancel, deselect, menu";
pub const KEY_UNDO: &str = "Undo";
pub const KEY_CARDS: &str = "Show or hide the ship card";
pub const KEY_JOURNAL: &str = "Toggle the Journal tab";
pub const KEY_HOVER: &str = "Toggle cards on ship hover";
pub const KEY_SHIP_LABELS: &str = "Toggle ship labels on the table";
pub const KEY_FOCUS: &str = "Flip a held obstacle or focus the selected ship";
pub const KEY_HELP: &str = "This help";

/// Czas obiegu w diagnostyce.
pub fn rtt_line(rtt_ms: Option<u128>) -> String {
    rtt_ms.map_or("RTT -".to_string(), |ms| format!("RTT {ms} ms"))
}

// --- Statek ---------------------------------------------------------------------------------

pub const HULL: &str = "Hull";
pub const SHIELDS: &str = "Shields";
pub const REVEAL: &str = "Reveal";
pub const EXECUTE: &str = "Execute";
pub const FLIP: &str = "Flip";
pub const NO_CARD_TEXT: &str = "(card text not in the card data in use)";
pub const IMPORT_SQUAD: &str = "Import squad...";
pub const IMPORT_TITLE: &str = "Import squad";
pub const IMPORT_HELP: &str = IMPORT_CARD_BODY;
pub const POINTS_SET: &str = "Points";
pub const IMPORT_EMPTY: &str = "No list yet.";
pub const NO_SQUAD_NAME: &str = "(no name)";
pub const IMPORT_COLUMNS: [&str; 5] = ["Pilot", "Ship", "Init", "Points", "Loadout"];

pub fn import_from(builder: &str) -> String {
    format!("from {builder}")
}

pub fn import_total(squad: &icewing_core::squad::Squad, xwa: bool) -> String {
    let set = &squad.points_set;
    let points = squad.points;
    if xwa && points == 25 && squad.ships.len() == 2 {
        return format!("Blitzwing · 25/25 points · {set}");
    }
    let limit = if xwa { "/50" } else { "" };
    format!("{points}{limit} points · {set}")
}

pub fn import_warnings(count: usize, placed: bool) -> String {
    let noun = if count == 1 { "warning" } else { "warnings" };
    if placed {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun} · You can still place this squad.")
    }
}
pub const PLACE_SQUAD: &str = "Place squad";
pub const SQUADS_REQUIRED: &str = "Both players must import their squads first";
pub const SLAM_DIAL: &str = "Choose a maneuver on the dial.";
pub const SATELLITE_SETUP: &str =
    "Place the center in the teal area. Q / E rotate by 15°, Shift + Q / E by 1°. Esc cancels.";
pub const OBJECTIVE_DISTANCE: &str =
    "Take turns placing objectives at range 3 from #0 and beyond range 2 from all others.";
pub const OWN_EDGE_FIRST: &str = "Place your first at range 2–4 from your edge, then your second at range 2–4 from your opponent’s edge.";
pub const OPPOSITE_EDGE: &str = "Place yours at range 2–4 from your opponent’s edge.";
pub const DROP_CACHE: &str =
    "Place the cache in the shaded area at range 1 from the towing ship. Press Esc to cancel.";
pub const ASSAULT_SCORING: &str = "From round 2, score 2 points for controlling satellites or 4 for controlling more than your opponent. Count ships at range 0–1. Medium and large ships count twice.";
pub const SCRAMBLE_SCORING: &str = "From round 2, use Scramble at range 0–1 to take control. Score 2 points for controlling satellites or 4 for controlling more than your opponent.";
pub const KNOWLEDGE_SCORING: &str = "From round 2, Transmit at range 0–1 uses a data cache charge. Score 2 points for having Ancient Knowledge or 4 for having it on more ships than your opponent.";
pub const SALVAGE_SCORING: &str = "From round 2, use Tow at range 0–1 to collect a supply cache. Score 2 points for towing caches or 4 for towing more than your opponent.";
pub const FORGET_KNOWLEDGE: &str =
    "You scored 4 points. Choose one ship below to discard Ancient Knowledge.";

pub fn jettison(cache: u8) -> String {
    format!("Jettison #{cache}")
}

pub fn place_satellite(index: usize, active: bool, cache: bool) -> String {
    let marker = if cache { "cache" } else { "satellite" };
    if active {
        format!("Place #{index} · Esc to cancel")
    } else {
        format!("Place {marker} #{index}")
    }
}

pub fn placing_satellite(who: &str, index: usize, cache: bool) -> String {
    let marker = if cache { "cache" } else { "satellite" };
    format!("{who} places {marker} #{index}")
}

pub fn cache_label(index: usize, charged: bool) -> String {
    let state = if charged { "Charged" } else { "Spent" };
    format!("#{index} · {state}")
}

pub fn dropped_cache_label(index: u8) -> String {
    format!("Cache #{index} · Origin")
}
pub const SQUAD_PLACED: &str = "Your squad is on the table.";
pub const NO_DATA_FOR_IMPORT: &str = "No card data: install the pack to import lists.";

// --- Karty (dok, podgląd, powiększenie; UI.5) ------------------------------------------------

pub const SET_CARDS: &str = "Cards";
pub const SET_CARDS_HINT: &str =
    "Right-click a card in the dock to read it. On touchscreens, tap its name.";
pub fn card_view_label(view: crate::data_update::CardView) -> &'static str {
    use crate::data_update::CardView::*;
    match view {
        Names => "Names only",
        Descriptions => "Names and descriptions",
        Original => "Original cards",
    }
}
pub const CARD_LOADING: &str = "Loading...";
pub const TEST_SHIP: &str = "Test ship";
pub const HIDE_CARD: &str = "Hide card (C)";
pub const SHOW_CARD: &str = "Show card (C)";
/// Podpis pod nazwą w doku: czyj statek, statek, punkty, wyposażenie.
pub fn dock_subtitle(mine: bool, card: Option<&ShipCard>) -> String {
    let who = if mine { "Your ship" } else { "Opponent" };
    match card {
        Some(c) => format!(
            "{who} \u{b7} {} \u{b7} {} pts \u{b7} loadout {}/{}",
            c.ship.name,
            c.points,
            c.upgrade_points(),
            c.loadout
        ),
        None => format!("{who} \u{b7} {TEST_SHIP}"),
    }
}

/// Statek, inicjatywa, punkty i wyposażenie (widok tekstowy karty pilota).
pub fn card_summary(card: &ShipCard) -> String {
    format!(
        "{}  |  Init {}  |  {} pts  |  loadout {}/{}",
        card.ship.name,
        card.initiative,
        card.points,
        card.upgrade_points(),
        card.loadout
    )
}

/// Ataki i zwrotność (widok tekstowy karty pilota).
pub fn card_stats(card: &ShipCard) -> String {
    let attacks: Vec<String> = card
        .attacks
        .iter()
        .map(|a| {
            format!(
                "{} {}",
                a.value,
                a.arc.trim_end_matches(" Arc").to_lowercase()
            )
        })
        .collect();
    format!(
        "Attack {}  |  Agility {}",
        if attacks.is_empty() {
            "-".into()
        } else {
            attacks.join(", ")
        },
        card.agility
    )
}

/// Krótki rozmiar bazy statku testowego.
pub fn base_size(size: BaseSize) -> &'static str {
    match size {
        BaseSize::Small => "small base",
        BaseSize::Medium => "medium base",
        BaseSize::Large => "large base",
    }
}

// --- Kości, dziennik ------------------------------------------------------------------------

pub const ROLL: &str = "Roll";
pub const CHOOSE_ROLL: &str = "Resolve first";
pub const ROLL_OVERLAP: &str = "Friendly overlap";
pub const TRAY_ATTACK: &str = "Attack";
pub const TRAY_DEFENSE: &str = "Defense";
pub const JOURNAL: &str = "Journal";
pub const CHAT: &str = "Chat";
pub const SEND: &str = "Send";

// --- Migawka --------------------------------------------------------------------------------

pub const SNAPSHOT_TITLE: &str = "The host has a different game state";
pub const ACCEPT: &str = "Accept host state";
pub const DECLINE: &str = "Stay offline";

pub fn snapshot_body(seq: u64, local_seq: u64) -> String {
    let host = if seq == 0 {
        "The host opened an empty table.".to_owned()
    } else {
        format!("The host has {seq} recorded actions.")
    };
    format!(
        "{host} Your local save for this host has {local_seq}.\n\nJoining replaces your local save with the host's game. If you meant to resume a different match, choose Stay offline and ask the host to open it from Continue."
    )
}

// --- Wersja danych kart -------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_UPDATES: &str = "Check for card data updates at startup";
#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_UPDATES_HINT: &str = "Asks GitHub (YASB, raithos/xwing) for new card data at \
                                      every start. Images are never downloaded.";
pub const VERSIONS: &str = "Versions in the store";
pub const PIN: &str = "Pin";
pub const UNPIN: &str = "Unpin";
pub const PINNED: &str = "pinned";
pub const IN_USE: &str = "in use";
pub const NO_CARD_DATA: &str = "No card data (test ships only).";
pub const NO_STORE: &str = "Card data store unavailable; using the pack directly.";
pub const CHECKING: &str = "Checking YASB for new card data...";
pub const CHECK_SKIPPED: &str = "No update check this time (see the log for the reason).";
pub const CHECK_OFFLINE: &str = "No connection to GitHub; using the stored card data.";
pub const CHECK_DISABLED_SETTING: &str = "Update check is off (setting).";
#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_DISABLED_OFFLINE: &str = "Update check is off (--offline).";
#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_DISABLED_SCRIPT: &str = "Update check is off (script / screenshot mode).";
#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_DISABLED_NO_PACK: &str = "Update check is off (no pack).";
#[cfg(not(target_arch = "wasm32"))]
pub const CHECK_DISABLED_NO_STORE: &str = "Update check is off (no card data store).";
pub const UPDATE_AFTER_GAME: &str = "It will be used after this game.";
pub const UPDATE_PINNED: &str = "Your pinned version stays in use.";
pub const HOST_NO_DATA: &str = "The host plays without card data; so do you in this game.";
pub const REASON_OFFLINE: &str = "offline mode (--offline), so it cannot be downloaded from YASB";
pub const REASON_NO_YASB: &str =
    "the host's data has no YASB layer and it is not in your card data store";
pub const REASON_NO_STORE: &str = "your card data store is unavailable";

pub fn short_hex(d: &[u8]) -> String {
    d.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// Pierwsze 7 znaków SHA (jak w GitHubie).
pub fn short_sha(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

fn sha_bytes(sha: &[u8; 20]) -> String {
    sha.iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..7]
        .to_string()
}

pub fn origin(o: icewing_update::Origin) -> &'static str {
    match o {
        icewing_update::Origin::Bundled => "from the pack",
        icewing_update::Origin::Github => "from YASB",
        icewing_update::Origin::Host => "from a host",
    }
}

/// Pochodzenie w jednym słowie (panel diagnostyki).
pub fn origin_short(o: icewing_update::Origin) -> &'static str {
    match o {
        icewing_update::Origin::Bundled => "pack",
        icewing_update::Origin::Github => "YASB",
        icewing_update::Origin::Host => "host",
    }
}

/// Opis wersji: krótki skrót, YASB, XWA, pochodzenie.
pub fn version_line(info: &icewing_update::VersionInfo) -> String {
    let yasb = info.yasb_sha.as_deref().map_or("none", short_sha);
    format!(
        "{}  YASB {yasb}  XWA {}  {}",
        &info.data_hash[..info.data_hash.len().min(8)],
        info.xwa_version.as_deref().unwrap_or("-"),
        origin(info.origin)
    )
}

pub fn up_to_date(sha: &str) -> String {
    format!("Card data is up to date (YASB {}).", short_sha(sha))
}

pub fn rejected_update(sha: &str) -> String {
    format!(
        "New YASB data ({}) failed the checks; keeping the current card data.",
        short_sha(sha)
    )
}

/// Powiadomienie o nowej wersji danych kart.
pub fn new_card_data(
    sha: &str,
    xwa: Option<&str>,
    report: &icewing_data::overlay::OverlayReport,
) -> String {
    let added = report.added_pilots.len() + report.added_upgrades.len();
    let changed = report.changed_pilots.len() + report.changed_upgrades.len();
    format!(
        "New card data from YASB {}, XWA {}: {added} new and {changed} changed cards.",
        short_sha(sha),
        xwa.unwrap_or("-")
    )
}

/// Gość: wersja hosta przyjęta.
pub fn using_host_data(data_hash: &[u8; 32]) -> String {
    format!("Using host's card data {}.", short_hex(data_hash))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn downloading_host_data(yasb_sha: &[u8; 20]) -> String {
    format!(
        "Downloading the host's card data from YASB ({})...",
        sha_bytes(yasb_sha)
    )
}

/// Host: zapis z inną wersją danych.
pub fn save_data_used(data_hash: &[u8; 32]) -> String {
    format!(
        "Using card data {} from the saved game.",
        short_hex(data_hash)
    )
}

pub fn save_data_missing(data_hash: &[u8; 32]) -> String {
    format!(
        "Saved with card data {}, not available; using current.",
        short_hex(data_hash)
    )
}

pub fn reason_other_base(base_hash: &[u8; 32]) -> String {
    format!(
        "the host uses a different pack ({}); install the same pack as the host",
        short_hex(base_hash)
    )
}

/// Błąd magazynu po angielsku (szczegóły po polsku idą do logu).
pub fn store_error(e: &icewing_update::StoreError) -> String {
    use icewing_update::{FetchError, StoreError};
    match e {
        StoreError::Fetch(f) => match f {
            FetchError::Network(_) => "no connection to GitHub".into(),
            FetchError::Status(c) => format!("GitHub answered HTTP {c}"),
            FetchError::Timeout => "the download timed out".into(),
            FetchError::TooLarge(_) => "the download was too large".into(),
            FetchError::Invalid(_) => "unexpected answer from GitHub".into(),
        },
        StoreError::HashMismatch { .. } => {
            "the data built from YASB differs from the host's (different app or pack version?)"
                .into()
        }
        StoreError::Rejected(_) => "the YASB data failed the checks".into(),
        StoreError::Io(_) => "cannot write to the card data store".into(),
        StoreError::Load(_) => "cannot read the card data".into(),
        StoreError::Bundle(_) => "invalid card data".into(),
        StoreError::Invalid(_) => "invalid version identifier".into(),
        StoreError::NotFound(_) => "the version is not in the card data store".into(),
    }
}

/// Gość: host gra na innej wersji danych kart.
pub fn host_other_data(data_hash: &[u8; 32], yasb_sha: &[u8; 20]) -> String {
    let yasb = if yasb_sha.iter().all(|b| *b == 0) {
        "none".to_string()
    } else {
        sha_bytes(yasb_sha)
    };
    format!(
        "The host uses different card data ({}, YASB {yasb}).",
        short_hex(data_hash)
    )
}

/// Gość: wersji danych hosta nie da się zdobyć.
pub fn data_unavailable(data_hash: &[u8; 32], reason: &str) -> String {
    format!(
        "Cannot play: the host's card data {} is not available ({reason}).",
        short_hex(data_hash)
    )
}

/// Host: gość ma inną wersję danych kart.
pub fn guest_other_data(data_hash: &[u8; 32]) -> String {
    format!(
        "The opponent has different card data ({}); waiting for them to switch to yours.",
        short_hex(data_hash)
    )
}

pub fn link(l: LinkState) -> &'static str {
    match l {
        LinkState::Offline => "offline",
        LinkState::Syncing => "syncing",
        LinkState::Live => "connected",
        LinkState::AwaitingDecision => "waiting for your decision",
        LinkState::AwaitingData => "waiting for matching card data",
        LinkState::Stopped => "network stopped",
    }
}

/// Nazwy z ustawień w momencie rozpoczęcia gry i z Hello. Nie wpływają na hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerNames {
    raw: [String; 2],
    visible: [String; 2],
}

impl Default for PlayerNames {
    fn default() -> Self {
        Self {
            raw: Default::default(),
            visible: [HOST.to_owned(), GUEST.to_owned()],
        }
    }
}

impl PlayerNames {
    pub fn set(&mut self, p: PlayerId, name: &str) {
        self.raw[usize::from(p.index())] = clip_name(name);
        self.visible = PlayerId::ALL.map(|id| {
            let nick = &self.raw[usize::from(id.index())];
            if nick.is_empty() || nick == NAME_HINT {
                player(id)
            } else {
                nick.clone()
            }
        });
        if self.visible[0] == self.visible[1] {
            self.visible[0].push_str(" · Host");
            self.visible[1].push_str(" · Guest");
        }
    }

    pub fn get(&self, p: PlayerId) -> &str {
        &self.visible[usize::from(p.index())]
    }

    pub fn result(&self, winner: Option<PlayerId>) -> String {
        winner.map_or_else(|| "Draw".into(), |p| format!("{} wins", self.get(p)))
    }

    pub fn first(&self, p: Option<PlayerId>) -> String {
        let name = p.map_or("not rolled yet", |p| self.get(p));
        format!("First player: {name}")
    }
}

/// Krótkie oznaczenie strony do opisów obiektów bez sesji.
pub fn player(p: PlayerId) -> String {
    match p {
        PlayerId::Host => HOST,
        PlayerId::Guest => GUEST,
    }
    .into()
}

pub const BUOY_SETUP: &str =
    "Click the mat to place the sensor buoy. Q/E rotates. Press Esc to cancel.";

pub fn place_buoy(st: &GameState, ship: ObjectId) -> String {
    format!("Place sensor buoy · {}", ship_label(st, ship))
}

pub fn ship_label(state: &GameState, id: ObjectId) -> String {
    match state.squad_ship(id) {
        Some(s) => format!("#{id} {}", s.name),
        None => state
            .devices
            .remote(id)
            .map_or_else(|| format!("#{id}"), |d| format!("#{id} {}", d.kind.name())),
    }
}

pub fn maneuver(m: &Maneuver) -> String {
    m.to_string()
}

/// Manewr słowami dla gracza ("2 bank left", "4 K-turn"); kod modu jest w [`maneuver`].
pub fn maneuver_name(m: &Maneuver) -> String {
    use icewing_core::geometry::{Bearing, Direction, ManeuverExtra as X};
    let side = match m.direction {
        Some(Direction::Left) => " left",
        Some(Direction::Right) => " right",
        None => "",
    };
    let shape = match (m.bearing, m.extra) {
        (Bearing::Straight, X::None) if m.speed == 0 => return "stop (0)".into(),
        (Bearing::Straight, X::Koiogran) => "K-turn",
        (Bearing::Straight, X::Reverse) => "reverse straight",
        (Bearing::Straight, _) => "straight",
        (Bearing::Bank, X::Reverse) => "reverse bank",
        (Bearing::Bank, X::Segnor) => "Segnor's loop",
        (Bearing::Bank, X::Sideslip) => "bank sideslip",
        (Bearing::Bank, _) => "bank",
        (Bearing::Turn, X::Segnor) => "Segnor's loop (turn)",
        (Bearing::Turn, X::Talon | X::TalonForward | X::TalonBackward) => "Tallon roll",
        (Bearing::Turn, X::Sideslip) => "turn sideslip",
        (Bearing::Turn, X::Reverse) => "reverse turn",
        (Bearing::Turn, _) => "turn",
    };
    let offset = match m.extra {
        X::TalonForward => " · forward",
        X::TalonBackward => " · back",
        _ => "",
    };
    format!("{} {shape}{side}{offset}", m.speed)
}

pub(crate) fn action_move(a: &ActionMove) -> String {
    match a {
        ActionMove::BarrelRoll { .. } => format!("barrel roll ({a})"),
        ActionMove::Boost { .. } => format!("boost ({a})"),
        _ => a.to_string(),
    }
}

pub fn face(f: DieFace) -> &'static str {
    match f {
        DieFace::Hit => "Hit",
        DieFace::Crit => "Crit",
        DieFace::Focus => "Focus",
        DieFace::Evade => "Evade",
        DieFace::Blank => "Blank",
    }
}

/// Krótki symbol ścianki do tacy kości.
pub fn face_short(f: DieFace) -> &'static str {
    match f {
        DieFace::Hit => "HIT",
        DieFace::Crit => "CRIT",
        DieFace::Focus => "FOC",
        DieFace::Evade => "EVD",
        DieFace::Blank => " - ",
    }
}

pub fn color(c: DieColor) -> &'static str {
    match c {
        DieColor::Red => "red",
        DieColor::Green => "green",
    }
}

/// Krótki toast rzutu przeciwnika (P-D4): wynik jest w tacce, nie w komunikacie.
pub fn roll_toast(who: &str, dice: usize, c: DieColor) -> String {
    format!("{who} rolls {dice} {}", color(c))
}

/// Napis pod statkiem: kadłub i tarcze liczbami (P-D5).
pub fn ship_label_health(hull: u16, shields: u16) -> String {
    format!("{hull}/{shields}")
}

pub fn ship_label_status(state: &GameState, id: ObjectId, hull: u16, shields: u16) -> String {
    let health = ship_label_health(hull, shields);
    if let Some(index) = state.mission.towing(id) {
        format!("{health} · Tow #{index}")
    } else if state.mission.knows(id) {
        format!("{health} · Knowledge")
    } else {
        health
    }
}

fn difficulty(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Blue => "blue",
        Difficulty::White => "white",
        Difficulty::Red => "red",
        Difficulty::Purple => "purple",
    }
}

/// Obowiązkowy rzut lub wybór może dotyczyć kilku statków po kolei.
pub fn ability_title(state: &GameState, ship: ObjectId, slot: CardSlot) -> String {
    let name = card_name(state, ship, slot);
    if matches!(slot, CardSlot::Device(_) | CardSlot::Tractor) {
        format!("{name} · {}", ship_label(state, ship))
    } else {
        name
    }
}

/// Nazwa karty statku (pilot albo ulepszenie) z karty w stanie.
pub fn card_name(state: &GameState, ship: ObjectId, slot: CardSlot) -> String {
    let card = state.ship(ship).and_then(|s| s.card.as_ref());
    match slot {
        CardSlot::Pilot => card.map_or_else(|| "pilot card".into(), |c| c.pilot.name.clone()),
        CardSlot::Upgrade(i) => card
            .and_then(|c| c.upgrades.get(usize::from(i)))
            .map_or_else(
                || format!("card {}", usize::from(i) + 1),
                |u| {
                    let fuses = state
                        .ship(ship)
                        .and_then(|s| s.card_state.get(&slot))
                        .map_or(0, |c| c.fuses);
                    if fuses > 0 {
                        format!("{} · Fuses {fuses}", u.card.name)
                    } else {
                        u.card.name.clone()
                    }
                },
            ),
        CardSlot::ShipAbility => card
            .and_then(|c| c.ship_ability_name.clone())
            .unwrap_or_else(|| "ship ability".into()),
        CardSlot::Obstacle(kind) => obstacle_kind(kind).into(),
        CardSlot::Tractor => "Tractor".into(),
        CardSlot::Device(kind) => kind.name().into(),
        CardSlot::Condition(id) => state
            .ship(ship)
            .and_then(|s| s.conditions.iter().find(|c| c.id == id))
            .filter(|c| !c.xws.is_empty())
            .map_or_else(
                || CARD_FACEDOWN.into(),
                |c| {
                    let name = condition_name(&c.xws);
                    if c.mission_points > 0 {
                        format!("{name} · {} MP", c.mission_points)
                    } else {
                        c.pilot_damage.map_or_else(
                            || name.into(),
                            |kind| format!("{name} · {}", kind.title()),
                        )
                    }
                },
            ),
        CardSlot::Damage(i) => state
            .ship(ship)
            .and_then(|s| s.damage.get(usize::from(i)))
            .filter(|c| c.faceup)
            .and_then(|c| c.kind)
            .map_or_else(|| "damage card".into(), |k| k.title().into()),
    }
}

fn ability_op(op: &AbilityOp) -> String {
    let signed = |d: i8| {
        if d > 0 {
            format!("+{d}")
        } else {
            d.to_string()
        }
    };
    match op {
        AbilityOp::CardCharge(d) => format!("{} charge", signed(*d)),
        AbilityOp::Force(d) => format!("{} force", signed(*d)),
        AbilityOp::Shields(d) => format!("{} shields", signed(*d)),
        AbilityOp::Token { token, delta } => format!("{} {}", signed(*delta), token_name(token)),
        AbilityOp::Flip => "flip".into(),
    }
}

fn counter(state: &GameState, ship: ObjectId, c: Counter) -> String {
    match c {
        Counter::Hull => "hull".into(),
        Counter::Shields => "shields".into(),
        Counter::Charges => "charges".into(),
        Counter::Force => "force".into(),
        Counter::UpgradeCharges(i) => {
            let name = state
                .ship(ship)
                .and_then(|s| s.card.as_ref())
                .and_then(|c| c.upgrades.get(usize::from(i)))
                .map_or_else(|| format!("card {}", i + 1), |u| u.card.name.clone());
            format!("{name} charges")
        }
    }
}

/// Nazwa frakcji z klucza XWS.
pub fn faction(xws: &str) -> &str {
    match xws {
        "rebelalliance" => "Rebel Alliance",
        "galacticempire" => "Galactic Empire",
        "scumandvillainy" => "Scum and Villainy",
        "resistance" => "Resistance",
        "firstorder" => "First Order",
        "galacticrepublic" => "Galactic Republic",
        "separatistalliance" => "Separatist Alliance",
        other => other,
    }
}

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::Setup => "Setup",
        Phase::Planning => "Planning",
        Phase::System => "System",
        Phase::Activation => "Activation",
        Phase::Engagement => "Engagement",
        Phase::End => "End",
    }
}

pub fn phase_round(state: &GameState) -> String {
    format!("{} - round {}", phase(state.phase), state.round)
}

pub fn roll_spec(s: &RollSpec) -> String {
    match s {
        RollSpec::Dice { color: c, count } => format!("{count} {} dice", color(*c)),
        RollSpec::Reroll { of, dice } => format!("reroll of {} dice from roll {of}", dice.len()),
        RollSpec::Index { n } => format!("a random index of {n}"),
        RollSpec::FirstPlayer => "for the first player".into(),
        RollSpec::Mission => "for a random mission".into(),
        RollSpec::MissionStrike { focus, .. } => {
            if *focus {
                "a mission roll with Focus".into()
            } else {
                "a mission roll".into()
            }
        }
        RollSpec::ProtonShot { focus, .. } => {
            if *focus {
                "a proton shot with Focus".into()
            } else {
                "a proton shot".into()
            }
        }
        RollSpec::Damage { hits, crits, .. } => format!("damage: {hits} hit, {crits} crit"),
        RollSpec::ExposeDamage { .. } => "to expose a damage card".into(),
        RollSpec::FriendlyOverlap { .. } => "1 attack die for friendly overlap".into(),
        RollSpec::Attack { count } => format!("{count} attack dice"),
        RollSpec::Defense { count } => format!("{count} defense dice"),
        RollSpec::ModReroll { source, dice } => {
            format!("reroll of {} dice with {}", dice.len(), mod_source(source))
        }
        RollSpec::Ability { color: c, count: 1 } => format!("1 {} die", color(*c)),
        RollSpec::Ability { color: c, count } => format!("{count} {} dice", color(*c)),
    }
}

pub const ANCIENT_KNOWLEDGE: &str = "Ancient Knowledge";

/// Źródło modyfikacji kości w dzienniku.
fn mod_source(s: &ModSource) -> String {
    match s {
        ModSource::Token(t) => token_name(t),
        ModSource::Force => "Force".into(),
        ModSource::Commando => "Commando team".into(),
        ModSource::AncientKnowledge => ANCIENT_KNOWLEDGE.into(),
        // Krok P.13.3: zdolność karty (nazwa karty w P.13.6).
        ModSource::Card { .. } => "card ability".into(),
    }
}

fn damage_cards(cards: &[DamageCard]) -> String {
    let up = cards.iter().filter(|c| c.faceup).count();
    match (cards.len() - up, up) {
        (0, 0) => "no cards".into(),
        (0, n) => format!("{n} faceup"),
        (n, 0) => format!("{n} facedown"),
        (down, up) => format!("{down} facedown, {up} faceup"),
    }
}

fn faces(fs: &[DieFace]) -> String {
    fs.iter().map(|f| face(*f)).collect::<Vec<_>>().join(", ")
}

fn ships(state: &GameState, ids: &[ObjectId]) -> String {
    ids.iter()
        .map(|i| ship_label(state, *i))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rodzaj wiersza dziennika (kolor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Chat,
    Action,
    /// Odkryta karta uszkodzenia, również naprawiająca się natychmiast.
    Crit,
    /// Kolizja, odrzucenie, błąd.
    Alert,
    /// Zdarzenie lokalne (sieć), nie z logu.
    Local,
}

/// Opis wpisu logu w dzienniku: wiersze z rodzajem. `state` to stan po wpisie (nazwy statków).
/// Pusty wynik = wpis pomijany (kroki techniczne rzutu).
pub fn describe(
    names: &PlayerNames,
    state: &GameState,
    actor: PlayerId,
    action: &Action,
    events: &[Event],
) -> Vec<(LineKind, String)> {
    let who = names.get(actor);
    let mut out = Vec::new();
    if let Action::Chat { text } = action {
        out.push((LineKind::Chat, format!("{who}: {text}")));
        return out;
    }
    // Faza końcowa: zdjęte żetony i odnowione liczniki w dwóch zbiorczych wierszach.
    let end_phase = matches!(action, Action::NextPhase);
    let mut cleared = Vec::new();
    let mut recovered = Vec::new();
    let mut events = events.iter().peekable();
    while let Some(ev) = events.next() {
        let line = match ev {
            Event::ManualApplied { rows, reversed, .. } => {
                let heading = reversed.map_or_else(
                    || format!("Manual · {} changes accepted by both players", rows.len()),
                    |seq| format!("Manual · Both players reversed entry #{seq}"),
                );
                out.push((LineKind::Action, heading));
                for (i, row) in rows.iter().enumerate() {
                    let prefix = if reversed.is_some() { "Undone · " } else { "" };
                    out.push((
                        LineKind::Action,
                        format!(
                            "{prefix}{}. {} · {}",
                            i + 1,
                            names.get(row.player),
                            crate::manual::describe(names, state, row.op)
                        ),
                    ));
                }
                continue;
            }
            Event::ScenarioSet { scenario } => {
                Some(format!("Mission · {}", scenario_name(*scenario)))
            }
            Event::MissionDrawn { scenario, draw, .. } => Some(format!(
                "{} #{draw} · {}",
                mission_draw_title(*draw),
                scenario_name(*scenario)
            )),
            Event::SatellitePlaced { index, .. } => {
                Some(format!("{who} placed objective #{index}"))
            }
            Event::ObstaclesSelected { xws, .. } if xws.is_empty() => {
                Some(format!("{who} cleared their obstacles"))
            }
            Event::ObstaclesSelected { xws, .. } => {
                let names = xws
                    .iter()
                    .map(|x| obstacle_key(x))
                    .collect::<Vec<_>>()
                    .join(", ");
                Some(format!("{who} chose {names}"))
            }
            Event::ObstaclePlaced { id, .. } => {
                Some(format!("{who} placed {}", obstacle_name(names, state, *id)))
            }
            Event::ObstacleRemoved { obstacle } => Some(format!(
                "{} removed",
                obstacle_name(names, state, *obstacle)
            )),
            Event::PlacedObstacleRemoved { device } | Event::DeviceRemoved { device } => {
                Some(format!("{} removed", device_label(names, device)))
            }
            Event::DevicePlaced { device, .. } if device.kind.is_buoy() => {
                Some(format!("{} placed", device_label(names, device)))
            }
            Event::DevicePlaced { device, .. }
                if device.kind == icewing_core::geometry::device::DeviceKind::Blaze =>
            {
                Some(format!(
                    "{} placed after detonation",
                    device_label(names, device)
                ))
            }
            Event::DevicePlaced {
                ship,
                device,
                launch,
            } => Some(format!(
                "{} {} {}",
                ship_label(state, *ship),
                if *launch { "launched" } else { "dropped" },
                device_label(names, device)
            )),
            Event::ShieldsShared { carrier, count } => Some(format!(
                "{} · {count} shared shields",
                ship_label(state, *carrier)
            )),
            Event::Withdrew { ship } => {
                Some(format!("{} entered reserve", ship_label(state, *ship)))
            }
            Event::ReservePlaced { ship } => {
                Some(format!("{} arrived from reserve", ship_label(state, *ship)))
            }
            Event::Docked { ship, carrier } => Some(format!(
                "{} docked with {}",
                ship_label(state, *ship),
                ship_label(state, *carrier)
            )),
            Event::EmergencySelected { ship } => Some(format!(
                "{} · emergency launch selected",
                ship_label(state, *ship)
            )),
            Event::DeployedFrom {
                ship,
                carrier,
                emergency,
                success,
            } => Some(format!(
                "{} · {} from #{} · {}",
                ship_label(state, *ship),
                if *emergency {
                    "emergency deployment"
                } else {
                    "deployment"
                },
                carrier,
                if *success { "launched" } else { "blocked" }
            )),
            Event::RemoteDestroyed { device } => Some(format!("Remote #{device} removed")),
            Event::RemoteRelocated { device, .. } => Some(format!("Remote #{device} relocated")),
            Event::DeviceDetonated { device } => {
                Some(format!("{} detonated", device_label(names, device)))
            }
            Event::FuseChanged {
                device,
                fuses: count,
                ..
            } => Some(format!(
                "{} · {}",
                target_label(names, state, *device),
                fuses(*count)
            )),
            Event::BombEffect { ship, owner } => Some(format!(
                "{} affected by {}’s bomb",
                ship_label(state, *ship),
                names.get(*owner)
            )),
            Event::PilotDamageSelected { ship, kind } => Some(format!(
                "{} · {} on condition",
                ship_label(state, *ship),
                kind.title()
            )),
            Event::SecretRevealedAtEnd { .. } => None,
            Event::Decloaked { ship } => Some(format!("{} decloaked", ship_label(state, *ship))),
            Event::CacheAction {
                ship,
                cache,
                transmitted,
                success,
            } => {
                let name = ship_label(state, *ship);
                let action = if *transmitted { "Transmit" } else { "Tow" };
                Some(if *success {
                    format!("{name} · {action} · cache #{cache}")
                } else {
                    format!("{name} · {action} failed · no available cache in range")
                })
            }
            Event::KnowledgeDiscarded { ship } => Some(format!(
                "{} discarded Ancient Knowledge",
                ship_label(state, *ship)
            )),
            Event::CacheJettisoned { ship, cache } => Some(format!(
                "{} jettisoned cache #{cache}",
                ship_label(state, *ship)
            )),
            Event::CacheDropped { cache, .. } => Some(format!("{who} placed cache #{cache}")),
            Event::Scrambled { ship, satellite } => Some(format!(
                "{} took control of satellite #{satellite}",
                ship_label(state, *ship)
            )),
            Event::ScrambleFailed { ship } => Some(format!(
                "{} failed Scramble · no satellite at range 0–1",
                ship_label(state, *ship)
            )),
            Event::ObjectivesScored {
                player: p,
                round,
                points,
            } => Some(format!(
                "Round {round} · {} scores {points} objective points",
                names.get(*p)
            )),
            Event::GameEnded {
                winner: Some(winner),
                ..
            } if icewing_core::rules::mission::conceded(state).is_some() => Some(format!(
                "{} conceded · {}",
                names.get(winner.opponent()),
                names.result(Some(*winner))
            )),
            Event::GameEnded { winner, .. } if state.mission.scenario.is_strike() => Some(format!(
                "{} · {}",
                scenario_name(state.mission.scenario),
                names.result(*winner)
            )),
            Event::GameEnded { winner, scores } => Some(format!(
                "{} · {} {} – {} {}",
                names.result(*winner),
                names.get(PlayerId::Host),
                scores[0],
                scores[1],
                names.get(PlayerId::Guest)
            )),
            Event::TokensCleared { ship, tokens } => {
                let list: Vec<String> = tokens
                    .iter()
                    .map(|(t, n)| format!("{n} {}", token_name(t)))
                    .collect();
                cleared.push(format!(
                    "{} ({})",
                    ship_label(state, *ship),
                    list.join(", ")
                ));
                None
            }
            Event::CounterChanged {
                ship,
                counter: c,
                from,
                to,
            } if end_phase => {
                recovered.push(format!(
                    "{} {} {from} -> {to}",
                    ship_label(state, *ship),
                    counter(state, *ship, *c)
                ));
                None
            }
            Event::AbilityTargeted { ship, card, target } => {
                let source = card_name(state, *ship, *card);
                let label = ship_label(state, *target);
                // Toast mieści dwa wpisy. Po wydaniu Mocy przez Asajj dołącz
                // automatyczny stres do nazwy celu, żeby skutek pozostał widoczny.
                if let Some(Event::TokenAdded { ship, token, count }) = events.peek()
                    && ship == target
                {
                    let token = token_label(names, state, token);
                    let line = format!("{source} · +{token} ({count}) → {label}");
                    events.next();
                    Some(line)
                } else {
                    Some(format!("{source} targets {label}"))
                }
            }
            Event::AbilityUsed { ship, card, ops } => {
                let effects = if ops.is_empty() {
                    String::new()
                } else {
                    let list: Vec<String> = ops.iter().map(ability_op).collect();
                    format!(": {}", list.join(", "))
                };
                Some(format!(
                    "{who}: {} uses {}{effects}",
                    ship_label(state, *ship),
                    card_name(state, *ship, *card)
                ))
            }
            // Eskadra ma jeden wiersz (`SquadSpawned`).
            Event::ShipSpawned { .. } if matches!(action, Action::SpawnSquad { .. }) => None,
            Event::SquadSpawned {
                player: p,
                ships: ids,
            } => {
                let sq = state.player(*p).squad.as_ref();
                Some(format!(
                    "{who} placed squad {}: {} ships, {} points ({})",
                    sq.map_or("-".to_string(), |s| if s.name.is_empty() {
                        faction(&s.faction).to_string()
                    } else {
                        format!("'{}' ({})", s.name, faction(&s.faction))
                    }),
                    ids.len(),
                    sq.map_or(0, |s| s.points),
                    sq.map_or("", |s| s.points_set.as_str()),
                ))
            }
            Event::CardFlipped { ship, card, side_b } => {
                if let Some(text) = movement_toast(state, ev) {
                    out.push((LineKind::Alert, text));
                    continue;
                }
                let name = state
                    .ship(*ship)
                    .and_then(|s| s.card.as_ref())
                    .and_then(|c| c.upgrades.get(usize::from(*card)))
                    .map_or("card", |u| u.card.name.as_str());
                Some(format!(
                    "{who} flipped {name} of {} to side {}",
                    ship_label(state, *ship),
                    if *side_b { "B" } else { "A" }
                ))
            }
            Event::ShipSpawned { ship, owner } => Some(format!(
                "{who} placed {} for {}",
                ship_label(state, *ship),
                names.get(*owner)
            )),
            Event::PoseSet { object, .. } => Some(format!(
                "{who} moved {} by hand",
                ship_label(state, *object)
            )),
            Event::ManeuverSkipped { ship } => Some(format!(
                "{} skipped its execute maneuver step",
                ship_label(state, *ship)
            )),
            Event::ActionSkipped { ship } => {
                Some(format!("{} skipped its action", ship_label(state, *ship)))
            }
            Event::Moved {
                ship,
                kind,
                bumped,
                touched,
                maneuver: run,
                ..
            } => {
                let name = ship_label(state, *ship);
                let what = match (action, run) {
                    (_, Some(r)) => {
                        if let Some(text) = movement_toast(state, ev) {
                            out.push((LineKind::Alert, text));
                        } else if let Some(why) = match r.replaced {
                            Some(Replaced::PurpleWithoutForce) => Some("no force: purple maneuver"),
                            Some(Replaced::Ion) => Some("ionized: dial maneuver"),
                            _ => None,
                        } {
                            out.push((
                                LineKind::Alert,
                                format!(
                                    "{name}: {why} replaced by {} {}",
                                    difficulty(r.difficulty),
                                    maneuver(&r.maneuver)
                                ),
                            ));
                        }
                        match r.difficulty {
                            Difficulty::White => maneuver(&r.maneuver),
                            d => format!("{} ({})", maneuver(&r.maneuver), difficulty(d)),
                        }
                    }
                    (Action::ExecuteManeuver { maneuver: m, .. }, None) => maneuver(m),
                    (
                        Action::PerformAction {
                            action: ShipAction::Reposition(a),
                            ..
                        },
                        _,
                    )
                    | (Action::ExecuteActionMove { action_move: a, .. }, _) => action_move(a),
                    _ => String::new(),
                };
                let main = match kind {
                    MoveKind::Full => format!("{name}: {what}"),
                    MoveKind::Partial { part } => format!(
                        "{name}: {what}, partial ({}%)",
                        u32::from(*part) * 100 / u32::from(PART_MAX)
                    ),
                    MoveKind::Blocked => format!("{name}: {what} blocked"),
                };
                if !bumped.is_empty() {
                    out.push((
                        LineKind::Alert,
                        format!("{main} - COLLISION with {}", ships(state, bumped)),
                    ));
                } else {
                    out.push((LineKind::Action, main));
                }
                if !touched.is_empty() {
                    out.push((
                        LineKind::Alert,
                        format!(
                            "{name} touched {}",
                            touched
                                .iter()
                                .map(|id| obstacle_name(names, state, *id))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
                None
            }
            Event::Undone {
                of_seq,
                ops,
                applied,
                ..
            } => {
                let label = undo_ops(names, state, *of_seq, ops);
                // Cofnięcie odsłonięcia tarczy albo rzutu: jawny alarm u obu graczy (PLAN.md
                // 10b.1, "druga osoba kontroluje").
                let alert = ops
                    .iter()
                    .any(|o| matches!(o, UndoOp::DialRevealed { .. } | UndoOp::Roll { .. }));
                if *applied && alert {
                    out.push((LineKind::Alert, format!("{who} undid {label}")));
                    None
                } else if *applied {
                    Some(format!("{who} undid {label}"))
                } else {
                    out.push((
                        LineKind::Alert,
                        format!("{who} could not undo {label} (changed since)"),
                    ));
                    None
                }
            }
            Event::CounterChanged {
                ship,
                counter: c,
                from,
                to,
            } => Some(format!(
                "{} {}: {from} -> {to}",
                ship_label(state, *ship),
                counter(state, *ship, *c)
            )),
            Event::TokenAdded { ship, token, count } => Some(format!(
                "{} +{} ({count})",
                ship_label(state, *ship),
                token_label(names, state, token)
            )),
            Event::TokenRemoved { ship, token, count } => Some(format!(
                "{} -{} ({count})",
                ship_label(state, *ship),
                token_label(names, state, token)
            )),
            Event::PhaseChanged { .. } => Some(phase_round(state)),
            Event::DialCommitted {
                ship,
                replaced_revealed,
                ..
            } => {
                let name = ship_label(state, *ship);
                out.push((LineKind::Action, format!("{who} set the dial of {name}")));
                if *replaced_revealed {
                    out.push((
                        LineKind::Alert,
                        format!("{who} replaced the revealed, not executed dial of {name}"),
                    ));
                }
                None
            }
            Event::DialRevealed { ship, maneuver: m } => Some(format!(
                "{} reveals dial: {}",
                ship_label(state, *ship),
                maneuver(m)
            )),
            // Jeden wpis na losowanie misji, dopiero po ujawnieniu wyniku.
            Event::RollCommitted {
                spec: RollSpec::Mission,
                ..
            } => None,
            Event::RollCommitted { owner, spec, .. } => Some(format!(
                "{} rolls {}...",
                names.get(*owner),
                roll_spec(spec)
            )),
            Event::RollContributed { .. } => None,
            Event::DiceRolled { roll, .. }
                if let Some(roll) = state
                    .roll_results
                    .get(roll)
                    .and_then(|r| crate::game::MissionRoll::read(&r.outcome)) =>
            {
                Some(format!(
                    "{} · {} · {}",
                    ship_label(state, roll.ship),
                    mission_roll_result(roll),
                    faces(roll.faces)
                ))
            }
            Event::DiceRolled {
                owner,
                color: c,
                faces: fs,
                ..
            } => Some(format!(
                "{} rolled {}: {}",
                names.get(*owner),
                color(*c),
                faces(fs)
            )),
            Event::DiceAdded { of, faces: fs, .. } => {
                Some(format!("{who} added to roll {of} · {}", faces(fs)))
            }
            Event::DiceRerolled { of, faces: fs, .. } => {
                Some(format!("{who} rerolled (roll {of}): {}", faces(fs)))
            }
            Event::IndexDrawn {
                owner, n, value, ..
            } => Some(format!("{} drew {} of {n}", names.get(*owner), value + 1)),
            Event::DieFaceSet { roll, die, to, .. } => Some(format!(
                "{who} set die {} of roll {roll} to {}",
                die + 1,
                face(*to)
            )),
            Event::ChatPosted { .. } => None,
            Event::FirstPlayerRolled {
                host,
                guest,
                winner,
                ..
            } => {
                // Próby po 3 kości; ostatnia rozstrzyga.
                let tries: Vec<String> = host
                    .chunks(3)
                    .zip(guest.chunks(3))
                    .map(|(h, g)| format!("{} vs {}", faces(h), faces(g)))
                    .collect();
                Some(format!(
                    "First player roll: {} - first player: {}",
                    tries.join("; "),
                    names.get(*winner)
                ))
            }
            Event::Engaged { ship, target, dice } => {
                Some(engaged_line(state, *ship, *target, dice))
            }
            Event::TurretRotated { ship, to, .. } => Some(format!(
                "{who}: {} turns its turret to {}",
                ship_label(state, *ship),
                turret_name(*to)
            )),
            Event::Passed { ship, phase: ph } => Some(format!(
                "{} passes ({})",
                ship_label(state, *ship),
                phase(*ph)
            )),
            Event::RoundReset { round, dials } => {
                Some(format!("Round {round}: {dials} dials cleared"))
            }
            Event::ShipFled { name, .. } => Some(format!("{name} fled the battlefield")),
            Event::ShipDestroyed { name, .. } => {
                out.push((LineKind::Alert, format!("{name} destroyed and removed")));
                None
            }
            Event::ActionFailed {
                ship,
                action: ShipAction::CoordinateNoTarget,
                difficulty,
            } => Some(format!(
                "{} · {}",
                ship_label(state, *ship),
                coordinate_failed(*difficulty)
            )),
            Event::ActionFailed { ship, action, .. } => Some(format!(
                "{} failed {}",
                ship_label(state, *ship),
                ship_action(names, state, *ship, action)
            )),
            Event::ActionPerformed {
                ship,
                action: a,
                difficulty: d,
            } => {
                let color = match d {
                    Difficulty::Red | Difficulty::Purple => format!(" ({})", difficulty(*d)),
                    Difficulty::White | Difficulty::Blue => String::new(),
                };
                Some(format!(
                    "{who}: {} performs {}{color}",
                    ship_label(state, *ship),
                    ship_action(names, state, *ship, a)
                ))
            }
            Event::Jammed { ship, by } => {
                out.push((
                    LineKind::Alert,
                    format!(
                        "{} is jammed: {} chooses a green token or lock to remove",
                        ship_label(state, *ship),
                        names.get(*by)
                    ),
                ));
                None
            }
            Event::JamResolved { ship, token } => Some(match token {
                Some(t) => format!(
                    "{who}: jam on {} removed {}",
                    ship_label(state, *ship),
                    token_label(names, state, t)
                ),
                None => format!(
                    "{who}: jam on {}: nothing to remove",
                    ship_label(state, *ship)
                ),
            }),
            Event::DamageSuffered {
                ship,
                hits,
                crits,
                shields_lost,
                cards,
                ..
            } => {
                let target = ship_label(state, *ship);
                out.push((LineKind::Action, format!(
                    "{who}: {target} suffers {hits} hit, {crits} crit: {shields_lost} shield, {}",
                    damage_cards(cards)
                )));
                // Zdarzenie zachowuje stan z chwili rozdania. Direct Hit! i Panicked
                // Pilot mogą już być zakryte na statku po rozliczeniu tego kroku.
                for kind in cards.iter().filter(|c| c.faceup).filter_map(|c| c.kind) {
                    out.push((
                        LineKind::Crit,
                        format!("Crit · {} → {target}", kind.title()),
                    ));
                }
                None
            }
            Event::FacedownDealt { ship } => Some(format!(
                "{} received a facedown damage card",
                ship_label(state, *ship)
            )),
            Event::FaceupDealt { ship, kind } => {
                out.push((
                    LineKind::Crit,
                    format!("Crit · {} → {}", kind.title(), ship_label(state, *ship)),
                ));
                None
            }
            Event::DamageCardExposed {
                ship, card, kind, ..
            } => match (card, kind) {
                (Some(_), Some(k)) => {
                    out.push((
                        LineKind::Crit,
                        format!(
                            "Crit revealed · {} → {}",
                            k.title(),
                            ship_label(state, *ship)
                        ),
                    ));
                    None
                }
                (Some(_), None) => Some(format!(
                    "{who}: {} keeps the card facedown (empty damage deck)",
                    ship_label(state, *ship)
                )),
                (None, _) => Some(format!(
                    "{who}: {} has no damage card to expose",
                    ship_label(state, *ship)
                )),
            },
            Event::DamageRepaired {
                ship,
                kind,
                discarded,
                ..
            } => Some(format!(
                "{who}: {} repairs {}{}",
                ship_label(state, *ship),
                if *discarded {
                    "a facedown card"
                } else {
                    kind.map_or("a damage card", |k| k.title())
                },
                if *discarded { " (discarded)" } else { "" }
            )),
            // Krok 12b.2: przebieg ataku (widok w 12b.8).
            Event::DiceStepEnded { ship, .. } => Some(format!(
                "{who}: {} is done with the dice",
                ship_label(state, *ship)
            )),
            Event::AttackFinished {
                attacker,
                defender,
                result,
            } => Some(format!(
                "{} attack on {} finished: {} hit, {} crit",
                ship_label(state, *attacker),
                ship_label(state, *defender),
                result.hits,
                result.crits
            )),
            // Krok 12b.3: modyfikacja kości (widok w 12b.8).
            Event::DiceModified {
                ship,
                source,
                before,
                after,
                ..
            } => Some(format!(
                "{who}: {} spends {}: {} -> {}",
                ship_label(state, *ship),
                mod_source(source),
                faces(before),
                faces(after)
            )),
            // Krok P.13.1: zdarzenia silnika zdolności (dziennik w P.13.6).
            Event::TokenSpent { .. }
            | Event::ForceSpent { .. }
            | Event::AbilityStarted { .. }
            | Event::AbilityWaiting { .. }
            | Event::AbilityFinished { .. }
            | Event::AbilityOverflow { .. }
            | Event::ReviewingDamage { .. }
            | Event::ObstacleToken { .. }
            | Event::CardMove { .. }
            | Event::ActionEffect { .. }
            | Event::ConditionChanged { .. }
            | Event::CardTokensChanged { .. } => None,
        };
        if let Some(l) = line {
            out.push((LineKind::Action, l));
        }
    }
    if !cleared.is_empty() {
        out.push((
            LineKind::Action,
            format!("End phase: removed tokens: {}", cleared.join("; ")),
        ));
    }
    if !recovered.is_empty() {
        out.push((
            LineKind::Action,
            format!("End phase: recovered: {}", recovered.join("; ")),
        ));
    }
    out
}

/// Nazwa akcji statku do dziennika (`lock on #5`, `reload (Proton Torpedoes)`).
pub fn ship_action(
    names: &PlayerNames,
    state: &GameState,
    ship: ObjectId,
    a: &ShipAction,
) -> String {
    match *a {
        ShipAction::Slam(m) => format!("SLAM ({})", maneuver(&m)),
        ShipAction::RotateArc(facing) => format!("rotate arc ({})", turret_name(facing)),
        ShipAction::Lock { target } => token_label(names, state, &Token::Lock { target }),
        ShipAction::Jam { target } => format!("jam on #{target}"),
        ShipAction::Coordinate { target } => format!("coordinate #{target}"),
        ShipAction::Reinforce { aft } => {
            format!("reinforce ({})", if aft { "aft" } else { "fore" })
        }
        ShipAction::Reload { card } => {
            format!(
                "reload ({})",
                card_name(state, ship, CardSlot::Upgrade(card))
            )
        }
        other => action_kind(other.kind()).to_string(),
    }
}

/// Nazwa rodzaju akcji.
pub fn action_kind(k: ActionKind) -> &'static str {
    match k {
        ActionKind::Focus => "focus",
        ActionKind::Evade => "evade",
        ActionKind::Calculate => "calculate",
        ActionKind::Lock => "lock",
        ActionKind::Jam => "jam",
        ActionKind::Reinforce => "reinforce",
        ActionKind::Cloak => "cloak",
        ActionKind::Reload => "reload",
        ActionKind::Coordinate => "coordinate",
        // Krok P.13.1: zdolność karty "Action:" (interfejs P.13.6).
        ActionKind::BarrelRoll => "barrel roll",
        ActionKind::Boost => "boost",
        ActionKind::Slam => "SLAM",
        ActionKind::RotateArc => "rotate arc",
        ActionKind::Scramble => "Scramble",
        ActionKind::Transmit => "Transmit",
        ActionKind::Tow => "Tow",
        ActionKind::Card { .. } => "card action",
    }
}

pub fn token_name(t: &Token) -> String {
    match t {
        Token::ReinforceFore => "reinforce (fore)".into(),
        Token::ReinforceAft => "reinforce (aft)".into(),
        Token::Lock { target } => format!("lock on #{target}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

pub fn token_label(names: &PlayerNames, state: &GameState, token: &Token) -> String {
    match token {
        Token::Lock { target }
            if state.obstacles.on_table(*target) || state.devices.on_table(*target) =>
        {
            format!("lock on {}", target_label(names, state, *target))
        }
        other => token_name(other),
    }
}

/// Co cofnie wpis stosu cofania (przycisk `Undo`), np. `#57: shields 3 -> 2 on #4 Luke`.
pub fn undo_label(names: &PlayerNames, state: &GameState, entry: &UndoEntry) -> String {
    undo_ops(names, state, entry.seq, &entry.ops)
}

/// Opis wpisu cofania: skutek główny (`ops[0]`), skutki uboczne pominięte.
fn undo_ops(names: &PlayerNames, state: &GameState, seq: u64, ops: &[UndoOp]) -> String {
    match ops.first() {
        Some(op) => undo_op(names, state, seq, op),
        None => format!("#{seq}"),
    }
}

fn undo_op(names: &PlayerNames, state: &GameState, seq: u64, op: &UndoOp) -> String {
    let what = match op {
        UndoOp::ManualBatch { .. } | UndoOp::ManualBoundary => {
            "manual changes · both players must approve reversal".into()
        }
        UndoOp::Reserve { .. } => "reserve".into(),
        UndoOp::BoardChange { ship, .. } => format!("docking of {}", ship_label(state, *ship)),
        UndoOp::Deployed { ship, .. } => format!("deployment of {}", ship_label(state, *ship)),
        UndoOp::Pose {
            ship,
            dial_executed,
            ..
        } => {
            let kind = if dial_executed.is_some() {
                "maneuver"
            } else {
                "move"
            };
            format!("{kind} of {}", ship_label(state, *ship))
        }
        UndoOp::Counter {
            ship,
            counter: c,
            from,
            to,
        } => format!(
            "{} {from} -> {to} on {}",
            counter(state, *ship, *c),
            ship_label(state, *ship)
        ),
        UndoOp::TokenAdded { ship, token } => {
            format!(
                "+{} on {}",
                token_label(names, state, token),
                ship_label(state, *ship)
            )
        }
        UndoOp::TokenRemoved { ship, token } => {
            format!(
                "-{} on {}",
                token_label(names, state, token),
                ship_label(state, *ship)
            )
        }
        UndoOp::CardFlipped { ship, card } => {
            let name = state
                .ship(*ship)
                .and_then(|s| s.card.as_ref())
                .and_then(|c| c.upgrades.get(usize::from(*card)))
                .map_or("card", |u| u.card.name.as_str());
            format!("flip of {name} on {}", ship_label(state, *ship))
        }
        UndoOp::Phase { to, .. } => format!("{} (round {})", phase(to.0), to.1),
        UndoOp::Dial { ship, .. } => format!("dial of {}", ship_label(state, *ship)),
        UndoOp::DieFace {
            roll,
            die,
            from,
            to,
        } => format!(
            "die {} of roll {roll}: {} -> {}",
            die + 1,
            face(*from),
            face(*to)
        ),
        UndoOp::Spawned { ships: ids, squad } => {
            if *squad {
                format!("squad placement ({} ships)", ids.len())
            } else {
                format!("placing {}", ships(state, ids))
            }
        }
        UndoOp::DialChanged { ship, .. } => format!("dial of {}", ship_label(state, *ship)),
        UndoOp::DialRevealed { ship, .. } => {
            format!("dial reveal of {}", ship_label(state, *ship))
        }
        UndoOp::Roll { roll, after, .. } => match after {
            Some(_) => format!("roll {roll} and its result"),
            None => format!("roll {roll} (not revealed yet)"),
        },
        UndoOp::ShipRound { ship, .. } => format!("turn of {}", ship_label(state, *ship)),
        UndoOp::FirstPlayer { to, .. } => match to {
            Some(p) => format!("first player {}", names.get(*p)),
            None => "first player".into(),
        },
        UndoOp::DialRemoved { ship, .. } => format!("dial of {}", ship_label(state, *ship)),
        UndoOp::ShipRemoved { data, .. } => format!("removal of {}", data.name),
        UndoOp::Pending { item, .. } => {
            format!("required step of {}", ship_label(state, item.ship))
        }
        UndoOp::TokensCleared { ship, .. } => {
            format!("end phase tokens of {}", ship_label(state, *ship))
        }
        UndoOp::Ability { ship, card } => format!(
            "{} of {}",
            card_name(state, *ship, *card),
            ship_label(state, *ship)
        ),
        UndoOp::Turret { ship, to, .. } => format!(
            "turret {} of {}",
            turret_name(*to),
            ship_label(state, *ship)
        ),
        UndoOp::ActionPerformed { ship, kind } => format!(
            "{} action of {}",
            action_kind(*kind),
            ship_label(state, *ship)
        ),
        UndoOp::IonManeuver { ship } => format!("ion maneuver of {}", ship_label(state, *ship)),
        UndoOp::RoundActionsCleared { ship, .. } => {
            format!("round actions of {}", ship_label(state, *ship))
        }
        UndoOp::DamageCards { ship, .. } => {
            format!("damage cards of {}", ship_label(state, *ship))
        }
        UndoOp::Attack { .. } => "attack step".into(),
        UndoOp::Dice { roll, .. } => format!("dice change in roll {roll}"),
        // Krok P.13.1: stan silnika zdolności (interfejs P.13.6).
        UndoOp::Abilities { .. } => "card ability".into(),
        UndoOp::Conditions { .. } => "condition card".into(),
        UndoOp::CardTokens { .. } => "tokens on a card".into(),
        UndoOp::Sealed => "card roll (sealed)".into(),
        UndoOp::Scenario { .. } | UndoOp::MissionOverride { .. } => "mission selection".into(),
        UndoOp::HalfPoints { .. } => "half points".into(),
        UndoOp::MissionPoint { .. } => "mission point on condition".into(),
        UndoOp::Objectives { round, .. } => format!("objective points in round {round}"),
        UndoOp::Conceded => "concession".into(),
        UndoOp::GameEnded { .. } => "end of game".into(),
        UndoOp::Activation { .. } => "activation step".into(),
        UndoOp::SatellitePlaced { index, .. } => format!("placement of objective #{index}"),
        UndoOp::ObstacleSelection { .. } => "obstacle selection".into(),
        UndoOp::ObstaclePose { id, .. } | UndoOp::ObstacleFlipped { id, .. } => {
            format!("placement of {}", obstacle_name(names, state, *id))
        }
        UndoOp::Devices { .. } => "device effect".into(),
        UndoOp::ObstacleRemoved { id, .. } => {
            format!("removal of {}", obstacle_name(names, state, *id))
        }
        UndoOp::Caches { .. } => "cache or condition".into(),
        UndoOp::Scrambled { satellite, .. } => format!("control of satellite #{satellite}"),
        UndoOp::AttackHistory { ship, .. } => {
            format!("attacks this round of {}", ship_label(state, *ship))
        }
    };
    format!("#{seq}: {what}")
}

pub fn rejected(state: &GameState, error: &ActionError) -> String {
    match error {
        ActionError::Rule(r) => format!("Rules: {}", rule_reason(state, r)),
        ActionError::InvalidSquad => "Squad cards do not match the game’s card data".into(),
        ActionError::CoordinateTargetRequired => "Choose a friendly target in range".into(),
        ActionError::AbilityDenied { reason } => {
            use icewing_core::action::AbilityDeny::*;
            match reason {
                NoAbility => "This card has no such ability",
                Mandatory => "This ability resolves automatically",
                NotImplemented => "This card ability is not implemented",
                Busy => "Finish the current ability first",
                NotNow => "This ability cannot be used at this time",
                Limit => "Ability limit reached",
                Condition => "Ability requirements are not met",
                CannotPay => "Cannot pay the ability cost",
                NoTarget => "No valid target",
                OutOfRange => "Target outside range or arc",
                WrongSide => "Target belongs to the wrong side",
                BadTarget => "Invalid target selection",
                NoWaitingRun => "No decision pending",
                NotYourInput => "Waiting for the other player",
                BadInput => "Invalid choice",
            }
            .into()
        }
        other => format!("Action rejected: {other}"),
    }
}

pub fn coordinate_failed(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Red => "Coordinate failed. No valid target in range. +1 stress.",
        Difficulty::Purple => "Coordinate failed. No valid target in range. -1 Force.",
        _ => "Coordinate failed. No valid target in range.",
    }
}

/// Zamiana za stres wynika z faktycznego wykonania, a zamknięcie podpór
/// z obrotu karty, również po manewrze częściowym lub odroczonym wyborze.
pub fn movement_toast(state: &GameState, event: &Event) -> Option<String> {
    match event {
        Event::Moved {
            ship,
            maneuver: Some(run),
            ..
        } if run.replaced == Some(Replaced::RedWhileStressed) => Some(format!(
            "Stressed. Red replaced by {} {} · {}",
            difficulty(run.difficulty),
            maneuver_name(&run.maneuver),
            ship_label(state, *ship)
        )),
        Event::CardFlipped {
            ship,
            card,
            side_b: false,
        } => {
            let upgrade = state
                .ship(*ship)?
                .card
                .as_ref()?
                .upgrades
                .get(usize::from(*card))?;
            let name = match upgrade.card.xws.as_str() {
                "landingstruts" => "Landing Struts",
                "grapplingstruts" => "Grappling Struts",
                _ => return None,
            };
            Some(format!("{name} closed · {}", ship_label(state, *ship)))
        }
        _ => None,
    }
}

pub fn collision_toast(state: &GameState, ship: ObjectId, bumped: &[ObjectId]) -> String {
    format!(
        "Collision! {} bumped into {}",
        ship_label(state, ship),
        ships(state, bumped)
    )
}

// --- Menu statku i pasek cofania (krok 10b.4) ------------------------------------------------

pub const NO_DIAL_DATA: &str = "(no dial data for this ship)";
pub const SHOW_TEMPLATE: &str = "Show template";
pub const HIDE_TEMPLATE: &str = "Hide template";
pub const TEMPLATE_HINT: &str = "Template used for this ship's last move";
pub const ALL_MOVES: &str = "All moves";
pub const ALL_MOVES_HINT: &str =
    "Moves not on this ship's action bar or cards (card text can still grant them).";
pub const OTHER_MANEUVER: &str = "Other maneuver";
pub const OTHER_MANEUVER_HINT: &str =
    "A maneuver without the dial (ion, card effects). The dial does not change.";
pub const COLOR: &str = "Color:";
pub const COLOR_DIAL: &str = "As on dial";
pub const ATTACK: &str = "Attack";
pub const PASS: &str = "Pass";
pub const SKIP_ACTION: &str = "Skip action";
pub const ATTACK_PICK: &str = "Choose a target from the list or on the mat (Esc cancels).";
pub const ALIGN_FORWARD: &str = "Forward";
pub const ALIGN_CENTER: &str = "Center";
pub const ALIGN_BACK: &str = "Back";
/// Krótki znacznik zablokowanego wyrównania (pełny powód: [`align_blocked`]).
pub const ALIGN_BLOCKED: &str = "Blocked";
pub const CANCEL: &str = "Cancel";
pub const FORWARD_BUTTON: &str = "Forward";
pub const MOVE_BARREL_ROLL: &str = "Barrel roll";
pub const MOVE_BOOST: &str = "Boost";
pub const MOVE_DECLOAK: &str = "Decloak";
pub const MOVE_ECHO_DECLOAK: &str = "Echo decloak";
pub const MOVE_VIPER_ROLL: &str = "Viper roll";
pub const MOVE_TURN_ROLL: &str = "Turn roll";
pub const MOVE_BARREL_ROLL_2: &str = "Barrel roll 2";
pub const MOVE_BOOST_2: &str = "Boost 2";
pub const MOVE_BOOST_TURN: &str = "Boost turn";
pub const MOVE_ADJUST: &str = "Adjust";
pub const MOVE_BOOST_STRAIGHT: &str = "Boost (straight)";
pub const MOVE_BOOST_TURN_2: &str = "Boost turn 2";
pub const UNDO_NOTHING: &str = "Nothing to undo";
pub const UNDO_WAIT: &str = "Waiting for the host to confirm the last action.";

pub fn difficulty_name(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Blue => "Blue",
        Difficulty::White => "White",
        Difficulty::Red => "Red",
        Difficulty::Purple => "Purple",
    }
}

pub fn side_button(d: Direction) -> &'static str {
    match d {
        Direction::Left => "Left",
        Direction::Right => "Right",
    }
}

/// Przycisk dopalacza: szablon i kierunek.
pub fn boost_button(bearing: Bearing, d: Option<Direction>) -> String {
    match (bearing, d) {
        (Bearing::Straight, _) => "Straight".into(),
        (Bearing::Bank, Some(Direction::Left)) => "Bank left".into(),
        (Bearing::Bank, Some(Direction::Right)) => "Bank right".into(),
        (Bearing::Turn, Some(Direction::Left)) => "Turn left".into(),
        (Bearing::Turn, Some(Direction::Right)) => "Turn right".into(),
        (b, None) => format!("{b:?}"),
    }
}

/// Przycisk beczki szablonem łuku lub skrętu (StarViper, Echo): strona i pochylenie.
pub fn slant_button(d: Direction, s: Slant) -> String {
    let side = match d {
        Direction::Left => "L",
        Direction::Right => "R",
    };
    match s {
        Slant::Forward => format!("{side} fwd"),
        Slant::Backward => format!("{side} back"),
    }
}

/// Odsłonięcie Echo do przodu łukiem w lewo albo w prawo.
pub fn echo_forward_button(d: Direction) -> String {
    match d {
        Direction::Left => "Fwd L".into(),
        Direction::Right => "Fwd R".into(),
    }
}

pub fn adjust_button(forward: bool) -> &'static str {
    if forward { "Forward" } else { "Back" }
}

/// Przycisk główny po odsłonięciu: krótko, sama prędkość (symbol manewru rysuje przycisk,
/// pełna nazwa jest w podpowiedzi), żeby nie nachodził na zakładki konsoli.
pub fn execute_label(m: &Maneuver) -> String {
    format!("{EXECUTE} {}", m.speed)
}

/// Podpowiedź przycisku głównego: pełna nazwa manewru.
pub fn execute_tip(m: &Maneuver) -> String {
    format!("{EXECUTE} {}", maneuver_name(m))
}

pub fn executed_label(m: &Maneuver) -> String {
    format!("Executed {}", maneuver_name(m))
}

/// Stan własnej tarczy w menu (gracz widzi swój zakryty wybór; przeciwnik nie).
pub fn own_dial_status(
    dial: Option<&Dial>,
    pick: Option<Maneuver>,
    secret_missing: bool,
) -> String {
    match dial {
        None => match pick {
            Some(m) => format!("Selected {} (sending...)", maneuver_name(&m)),
            None => "No maneuver selected.".into(),
        },
        Some(d) => match d.revealed.or(d.shown) {
            Some(m) if d.executed => executed_label(&m),
            Some(m) => format!("Revealed {}", maneuver_name(&m)),
            None if secret_missing => {
                "Dial set, but the choice is not on this computer: pick again.".into()
            }
            None => match pick {
                Some(m) => format!("Selected {} (hidden)", maneuver_name(&m)),
                None => "Dial set (hidden).".into(),
            },
        },
    }
}

/// Stan tarczy statku przeciwnika: bez treści zakrytej tarczy.
pub fn opp_dial_status(dial: Option<&Dial>) -> String {
    match dial {
        None => "No maneuver.".into(),
        Some(d) => match d.revealed.or(d.shown) {
            None => "Maneuver set.".into(),
            Some(m) if d.executed => executed_label(&m),
            Some(m) => format!("Revealed {}", maneuver_name(&m)),
        },
    }
}

/// Powód wyszarzenia przycisku w menu (krótko, po najechaniu).
pub fn blocked_reason(state: &GameState, e: &ActionError) -> String {
    match e {
        // Ten sam tekst co w panelu kolejki i w komunikacie po odrzuceniu.
        ActionError::Rule(r) => rule_reason(state, r),
        ActionError::NotOwner(_) => "not your ship".into(),
        ActionError::NoDial(_) => "no hidden dial".into(),
        ActionError::DialAlreadyRevealed(_) => "already revealed".into(),
        ActionError::UnknownObject(_) => "the ship is gone".into(),
        ActionError::InvalidTarget(_) => "not an enemy ship".into(),
        ActionError::Move(_) => "not possible for this base".into(),
        ActionError::CannotPay { .. } => "not enough to pay the cost".into(),
        ActionError::InvalidActionTarget(_) => "not a valid target for this action".into(),
        ActionError::InvalidLockTarget(_) => "not a valid lock target".into(),
        ActionError::CannotReload { .. } => "nothing to reload on this card".into(),
        ActionError::InvalidJamChoice { .. } => "this token cannot be removed by the jam".into(),
        _ => "not possible now".into(),
    }
}

/// Podgląd wyrównania: ruch byłby zablokowany.
pub fn align_blocked(state: &GameState, bumped: &[ObjectId]) -> String {
    if bumped.is_empty() {
        "Blocked: the ship would not fit.".into()
    } else {
        let names: Vec<String> = bumped.iter().map(|id| ship_ref(state, *id)).collect();
        format!("Blocked: overlaps {}", names.join(", "))
    }
}

/// Przycisk paska cofania (`label` z [`undo_label`]).
pub fn undo_button(label: &str) -> String {
    format!("Undo {label}")
}

// --- Kolejka i przejścia faz (krok 10c.3) ---------------------------------------------------

pub const ROLL_FIRST_PLAYER: &str = "Roll first player";
pub const NEXT_PHASE: &str = "Next phase";
pub const OBSTACLES: &str = "Obstacles";
pub const OBSTACLE_IMPORT: &str = "A valid set of three obstacles is added with your squad. You can change it before the setup roll.";
pub const OBSTACLE_CHOOSE: &str = "Choose three different obstacles";
pub const OBSTACLE_XWS: &str = "These three are from your squad list.";
pub const OBSTACLE_TRAINING: &str =
    "For an empty training table, both players leave this selection unconfirmed.";
pub const OBSTACLE_CONFIRM: &str = "Confirm selection";
pub const OBSTACLE_USE_XWS: &str = "Use squad list";
pub const OBSTACLE_EDIT: &str = "Change selection";
pub const OBSTACLE_CLEAR: &str = "Clear selection";
pub const OBSTACLE_WAIT: &str = "Waiting for the other player's selection";
pub const OBSTACLE_OBJECTIVES: &str = "Place mission objectives first";
pub const OBSTACLE_ROLL: &str = "Roll for the first player on the top bar";
pub const OBSTACLE_YOUR_TURN: &str = "Pick any remaining obstacle";
pub const OBSTACLE_THEIR_TURN: &str = "Your opponent is placing an obstacle";
pub const OBSTACLE_DONE: &str = "All obstacles placed";
pub const OBSTACLE_DISTANCE: &str = "Stay beyond range 2 of the edges and beyond range 1 of other obstacles. Keep clear of objectives and ships.";
pub const OBSTACLE_DRAG: &str = "Place the center in the teal area. F flips the token. Q / E rotate by 15°, Shift + Q / E by 1°. Drag your last token to adjust it before the next placement.";
pub const ROTATE_SETUP: &str = "Q / E rotate · Shift for 1° · Esc cancels";
pub const OBSTACLE_SETUP: &str = "F flip · Q / E rotate · Shift for 1°";

pub fn obstacle_side(flipped: bool) -> &'static str {
    if flipped { "Side B" } else { "Side A" }
}

pub fn obstacle_kind(kind: ObstacleKind) -> &'static str {
    match kind {
        ObstacleKind::Asteroid => "Asteroid",
        ObstacleKind::Debris => "Debris cloud",
        ObstacleKind::Gas => "Gas cloud",
        ObstacleKind::Blaze => "Blaze",
        ObstacleKind::ElectroChaff => "Electro-Chaff Cloud",
        ObstacleKind::LooseCargo => "Loose Cargo",
        ObstacleKind::SpareParts => "Spare Parts",
    }
}

pub fn obstacle_key(xws: &str) -> String {
    for (prefix, short) in [
        ("coreasteroid", "Core"),
        ("core2asteroid", "TFA"),
        ("yt2400debris", "YT"),
        ("vt49decimatordebris", "VT"),
        ("gascloud", "Gas"),
        ("pomasteroid", "PoM A"),
        ("pomdebris", "PoM D"),
    ] {
        if let Some(id) = xws.strip_prefix(prefix) {
            return format!("{short} {id}");
        }
    }
    xws.to_owned()
}

fn obstacle_name(names: &PlayerNames, st: &GameState, id: ObjectId) -> String {
    if let Some(d) = st.devices.token(id) {
        return device_label(names, d);
    }
    st.obstacles.tokens.iter().find(|t| t.id == id).map_or_else(
        || format!("obstacle #{id}"),
        |t| format!("{} · {}", names.get(t.owner), obstacle_key(&t.xws)),
    )
}

pub fn device_label(names: &PlayerNames, d: &icewing_core::rules::devices::Device) -> String {
    let hull = if d.kind.is_team() {
        format!(
            " · Hull {}/2 · Charges {}/2",
            d.kind.hull().saturating_sub(d.damage),
            d.charges
        )
    } else if d.kind.is_buoy() {
        format!(" · {}/2", 2_u8.saturating_sub(d.damage))
    } else {
        String::new()
    };
    format!("{} · {} #{}{hull}", names.get(d.owner), d.kind.name(), d.id)
}

pub fn fuses(n: u8) -> String {
    format!("Fuse × {n}")
}

pub fn device_choice(
    own: bool,
    prompt: icewing_core::rules::devices::DevicePrompt,
) -> &'static str {
    use icewing_core::rules::devices::DevicePrompt::*;
    match (own, prompt) {
        (true, Seismic(_)) => "Seismic Charge · Click an obstacle",
        (true, Mine(_)) => "Mine · Click a ship",
        (false, Seismic(_)) => "Opponent choosing an obstacle",
        (false, Mine(_)) => "Opponent choosing a ship",
        (true, Order) => "Resolve next device",
        (false, Order) => "Opponent resolving devices",
        (true, Second { .. }) => "Place second Thermal Detonator",
        (false, Second { .. }) => "Opponent placing second device",
    }
}

pub fn mission_draw_title(draw: u32) -> &'static str {
    if draw > 1 {
        "Mission rerolled"
    } else {
        "Random mission"
    }
}

pub const YAVIN_RULES: &str = "Fly up the central trench. From round 2, batteries give each Rebel outside the trench on the Imperial half 1 stress at round end.\n\
In rounds 3–8, center a ship in the amber zone facing up the trench, within 45° of its axis. In Engagement, use Attack → Proton shot instead of a normal attack.\n\
Roll 4 red dice. Score 3 hits or crits to destroy the station. Spend a Focus before rolling to count focus results too.\n\
If the Rebels are wiped out or the station survives round 8, the Empire wins.";

pub fn campaign_defense(scenario: icewing_core::rules::mission::Scenario) -> &'static str {
    use icewing_core::rules::mission::Scenario;
    match scenario {
        Scenario::Coruscant => "Prevent the Republic from extracting the Chancellor.",
        Scenario::Endor => "Protect the bridge until the end of round 8.",
        _ => "Defend the exhaust port until the end of round 8.",
    }
}

pub fn campaign_rules(scenario: icewing_core::rules::mission::Scenario) -> &'static str {
    use icewing_core::rules::mission::Scenario;
    match scenario {
        Scenario::Trilogy(_) => {
            "From round 2, count ship centers in each ring as the End phase begins. More ships win the ring. Tied rings stay neutral. Gold rings count double.\n\
Control at least one ring to score 2 points. If you control more than your rival, score 4 instead. Add normal ship and half points.\n\
Win by eliminating the other squad or leading after round 8. Equal scores then mean a draw."
        }
        Scenario::Yavin => YAVIN_RULES,
        Scenario::Coruscant => {
            "Center a Republic ship in the amber rescue circle. During Engagement, use Attack → Rescue instead of a normal attack.\n\
Roll 4 red dice. You need 2 hits or crits. Spend a Focus before rolling to count focus results too.\n\
End a round with the carrier’s center inside the blue extraction zone. If the carrier is lost, rescue the Chancellor again.\n\
The Separatists win if the Republic is wiped out or fails to extract by the end of round 8."
        }
        Scenario::Endor => {
            "Center a Rebel ship in either amber circle. During Engagement, use Attack → Strike instead of a normal attack.\n\
Roll 4 red dice. Each generator needs 2 hits or crits in one roll. Spend a Focus before rolling to count focus results too.\n\
When both generators fall, strike the red bridge circle. A roll of 3 or more destroys the bridge.\n\
The Empire wins if the Rebels are wiped out or the bridge survives round 8."
        }
        _ => "",
    }
}

pub fn campaign_outcome(
    scenario: icewing_core::rules::mission::Scenario,
    won: bool,
) -> &'static str {
    use icewing_core::rules::mission::Scenario;
    match (scenario, won) {
        (Scenario::Coruscant, true) => "Chancellor extracted",
        (Scenario::Coruscant, false) => "Rescue failed",
        (Scenario::Endor, true) => "Bridge destroyed",
        (Scenario::Endor, false) => "Bridge defended",
        (_, true) => "Station destroyed",
        (_, false) => "Station defended",
    }
}

pub fn mission_roll_result(roll: crate::game::MissionRoll<'_>) -> String {
    use icewing_core::rules::mission::campaign::Target;
    let label = match (roll.target, roll.success()) {
        (None, true) => "Direct hit",
        (None, false) => "Shot missed",
        (Some(Target::Rescue), true) => "Chancellor aboard",
        (Some(Target::Rescue), false) => "Rescue failed",
        (Some(Target::Port), true) => "Port generator down",
        (Some(Target::Starboard), true) => "Starboard generator down",
        (Some(Target::Port), false) => "Port generator missed",
        (Some(Target::Starboard), false) => "Starboard generator missed",
        (Some(Target::Bridge), true) => "Bridge destroyed",
        (Some(Target::Bridge), false) => "Bridge missed",
    };
    let cost = if roll.focus { " · Focus spent" } else { "" };
    format!("{label} · {}/4{cost}", roll.hits())
}

pub fn trilogy_briefing(
    battle: icewing_core::rules::mission::trilogy::Battle,
) -> (&'static str, &'static str) {
    use icewing_core::rules::mission::trilogy::Battle::*;
    match battle {
        Blockade => (
            "Tantive IV blockade",
            "The corvette has gone silent. Contest the boarding lanes, then cover the escape pods.",
        ),
        Dunes => (
            "Dune Sea ambush",
            "A beacon in the wastes draws both patrols to the same canyon before the signal moves on.",
        ),
        Spaceport => (
            "Mos Eisley breakout",
            "The port is under fire. Secure the docking bays, then race for the outer jump lanes.",
        ),
        Detention => (
            "Detention block raid",
            "Cover the prison lifts, hold the transfer deck and clear a way to the hangars.",
        ),
        Pursuit => (
            "Station pursuit",
            "Fighters shadow the departing freighters. The chase crosses two patrol routes before the jump.",
        ),
        Yavin => (
            "Yavin approach",
            "Sweep the outer guns, split across the batteries and fight for the central approach.",
        ),
        Trench => (
            "Yavin trench run",
            "Three approach lanes narrow into a trench. The last fight is over a single vent.",
        ),

        Probe => (
            "Hoth probe hunt",
            "A probe broadcasts from the ice. Its signal splits into two trails leading out to the perimeter.",
        ),
        Ridge => (
            "Battle of Hoth",
            "The walker column is closing. Hold the ridge as the front collapses around Echo Base.",
        ),
        Evacuation => (
            "Echo Base evacuation",
            "The ion cannon opens a gap. Cover the launch bays and keep the transport lanes clear.",
        ),
        Asteroids => (
            "Asteroid chase",
            "Two safe passages through the belt swing across the map, then double back.",
        ),
        FleetHunt => (
            "Fleet pursuit",
            "A hidden freighter breaks cover. Search the formation and race for the debris trails.",
        ),
        CloudCity => (
            "Cloud City uprising",
            "Fire spreads from the freezing chamber to the platforms. Secure a route out of the city.",
        ),
        Bespin => (
            "Escape from Bespin",
            "Patrols close in from the cloud banks. Contest the rescue corridor and the orbital exits.",
        ),

        Palace => (
            "Palace rescue",
            "A rescue in the lower pit triggers a lockdown. Take the lift shafts and the two exit gates.",
        ),
        Carkoon => (
            "Great Pit of Carkoon",
            "Skiffs scatter across the dunes. The last foothold is the barge deck above the pit.",
        ),
        Speeder => (
            "Endor scout chase",
            "Match the scouts through a winding forest corridor before the warning gets out.",
        ),
        Bunker => (
            "Endor shield bunker",
            "Break through the forest perimeter and fight over the relay that feeds the shield.",
        ),
        Ambush => (
            "Endor fleet ambush",
            "The shield is still up. Break formation as the trap closes and regroup around the fleet.",
        ),
        Flagship => (
            "Flagship assault",
            "Flank the command ship, contest its shield domes and press in along the bridge axis.",
        ),
        Reactor => (
            "Reactor run",
            "The second station is open. Follow two bends in the access route to the reactor chamber.",
        ),
    }
}

pub fn scenario_name(scenario: icewing_core::rules::mission::Scenario) -> &'static str {
    use icewing_core::rules::mission::Scenario;
    match scenario {
        Scenario::Manual => "Manual objectives",
        Scenario::Blitzwing => "Blitzwing",
        Scenario::ChanceEngagement => "Chance Engagement",
        Scenario::Assault => "Assault at the Satellite Array",
        Scenario::Scramble => "Scramble the Transmissions",
        Scenario::AncientKnowledge => "Ancient Knowledge",
        Scenario::Salvage => "Salvage Mission",
        Scenario::Yavin => "Battle of Yavin",
        Scenario::Coruscant => "Siege of Coruscant",
        Scenario::Endor => "Battle Over Endor",
        Scenario::Trilogy(battle) => trilogy_briefing(battle).0,
    }
}

pub const ROLLING_FIRST_PLAYER: &str = "Rolling for the first player...";
pub const QUEUE_EMPTY_SETUP: &str = "Place squads, then start round 1.";
pub const QUEUE_EMPTY_SYSTEM: &str = "No initiative order in the System phase.";
pub const QUEUE_EMPTY_END: &str = "End of the round.";
pub const QUEUE_NO_SHIPS: &str = "No ships on the table.";
pub const QUEUE_DONE_PLANNING: &str = "dial set";
pub const QUEUE_DONE_ACTIVATION: &str = "activated";
pub const QUEUE_DONE_ENGAGEMENT: &str = "attacked or passed";
pub const QUEUE_CURRENT_PLANNING: &str = "needs a dial";
pub const QUEUE_CURRENT: &str = "up now";

/// Nazwa fazy w panelu kolejki.
pub fn phase_name(p: Phase) -> &'static str {
    phase(p)
}

/// Napis na środku ekranu przy zmianie fazy (UI.7); nowa runda z numerem.
pub fn phase_banner(p: Phase, round: u16, new_round: bool) -> String {
    if new_round && round > 0 {
        format!("Round {round} \u{b7} {}", phase(p))
    } else {
        phase(p).to_string()
    }
}

/// Podpowiedź przy aktywnym `Next phase`: dokąd prowadzi.
pub fn next_phase_hint(from: Phase, round: u16) -> String {
    let (to, r) = icewing_core::rules::advance(from, round);
    if r != round || from == Phase::Setup {
        format!("Go to the {} phase of round {r}", phase(to))
    } else {
        format!("Go to the {} phase", phase(to))
    }
}

// --- Pasek górny, kolejka, toasty, dziennik, kości (krok UI.3) ---------------------------------

pub const MENU: &str = "Menu";
pub const UNDO: &str = "Undo";
pub const ROUND: &str = "Round";
/// Fazy rundy na pasku górnym (kolejność jak w grze).
pub const PHASES: [&str; 5] = ["Planning", "System", "Activation", "Engagement", "End"];
pub const WAITING_OPPONENT: &str = "Waiting for opponent";
pub const COPY_INVITE: &str = "Copy invite code";
pub const INVITE_COPIED: &str = "Copied";
pub const QUEUE_TITLE: &str = "Initiative";
pub const COLLAPSE: &str = "Collapse";
pub const EXPAND: &str = "Expand";
pub const HIDE_JOURNAL: &str = "Hide the journal (J)";
pub const CHAT_HINT: &str = "Message";
pub const DICE_BUSY: &str = "Wait for your previous roll";

/// Najechanie na plakietkę połączenia: stan sieci, czas obiegu i uwaga sieci.
pub fn link_tip(l: LinkState, rtt_ms: Option<u128>, note: Option<&str>) -> String {
    let rtt = rtt_ms.map_or("-".to_string(), |ms| format!("{ms} ms"));
    let mut s = format!("Connection: {}\nRTT: {rtt}", link(l));
    if let Some(n) = note {
        s.push('\n');
        s.push_str(n);
    }
    s
}

/// Wiersz kolejki po najechaniu: statek, gracz, inicjatywa i stan.
pub fn queue_row_tip(
    state: &GameState,
    ship: ObjectId,
    owner: &str,
    init: u8,
    hint: &str,
) -> String {
    let base = format!("{} ({}), initiative {init}", ship_label(state, ship), owner);
    if hint.is_empty() {
        base
    } else {
        format!("{base}: {hint}")
    }
}

/// Wiersz dziennika z akcji przeciwnika bez przedrostka gracza ("P2: ...") do toastu.
pub fn strip_player_prefix<'a>(line: &'a str, name: &str) -> &'a str {
    let prefix = format!("{name}: ");
    line.strip_prefix(prefix.as_str()).unwrap_or(line)
}

fn ships_n(n: u16) -> String {
    if n == 1 {
        "1 ship".into()
    } else {
        format!("{n} ships")
    }
}

/// Czego dotyczy odrzucona akcja (do komunikatu "no ... in this phase").
fn action_plural(a: &Action) -> Option<&'static str> {
    Some(match a {
        Action::ExecuteManeuver { .. }
        | Action::ExecuteTallon { .. }
        | Action::ExecuteManeuverAs { .. } => "maneuvers",
        Action::ExecuteActionMove {
            action_move: ActionMove::BarrelRoll { .. },
            ..
        } => "barrel rolls",
        Action::ExecuteActionMove {
            action_move: ActionMove::Boost { .. },
            ..
        } => "boosts",
        Action::ExecuteActionMove { .. } => "action moves",
        Action::DialReveal { .. } => "dial reveals",
        Action::Engage { .. } | Action::EngageObstructed { .. } => "attacks",
        Action::Pass { .. } => "passing",
        Action::RollCommit {
            spec: RollSpec::FirstPlayer,
            ..
        } => "first player rolls",
        Action::RollCommit {
            spec: RollSpec::Mission,
            ..
        } => "mission draws",
        _ => return None,
    })
}

/// Toast i dziennik po odrzuceniu własnej akcji: przy złej fazie mówi, czego nie wolno.
pub fn rejected_action(state: &GameState, action: &Action, error: &ActionError) -> String {
    use icewing_core::ability::{DamageChange, When, Window};
    match (error, action) {
        (
            ActionError::AbilityDenied {
                reason: icewing_core::action::AbilityDeny::NotNow,
            },
            Action::UseCardAbility {
                ship,
                card,
                ability,
            },
        ) if state
            .ship(*ship)
            .and_then(|s| icewing_core::rules::ability::program(state, s, *card))
            .and_then(|p| p.abilities.get(usize::from(*ability)))
            .is_some_and(|a| a.when == When::Window(Window::Damage(DamageChange::DealFaceup))) =>
        {
            "Use this card during Resolve damage when an enemy in your bullseye would receive a facedown card. In combat, wait for the defender to apply damage.".into()
        }
        (ActionError::Rule(RuleError::WrongPhase), Action::SetPose { .. }) => {
            "Rules: ships are moved by hand only during setup (use Undo)".into()
        }
        (ActionError::Rule(RuleError::WrongPhase), a) => match action_plural(a) {
            Some(what) => format!("Rules: no {what} in the {} phase", phase(state.phase)),
            None => rejected(state, error),
        },
        _ => rejected(state, error),
    }
}

/// Krótki powód blokady zasad (przycisk wyszarzony, toast po odrzuceniu akcji). Statki nazwą
/// pilota z inicjatywą ([`ship_ref`]), jak w interfejsie.
pub fn rule_reason(state: &GameState, e: &RuleError) -> String {
    let n = |id: ObjectId| ship_ref(state, id);
    match *e {
        RuleError::WrongPhase => "not allowed in this phase".into(),
        RuleError::NotYourTurn { ship } => {
            format!("{} is not up yet (initiative order)", n(ship))
        }
        RuleError::DialsMissing { count } => format!("{} without a dial", ships_n(count)),
        RuleError::NotActivated { count } => format!(
            "{} {} not activated",
            ships_n(count),
            if count == 1 { "has" } else { "have" }
        ),
        RuleError::NotEngaged { count } => format!(
            "{} {} not attacked or passed",
            ships_n(count),
            if count == 1 { "has" } else { "have" }
        ),
        RuleError::FirstPlayerMissing => "roll for the first player first".into(),
        RuleError::DialNotRevealed { ship } => format!("reveal the dial of {} first", n(ship)),
        RuleError::UseNextPhase => "the phase changes only with Next phase".into(),
        RuleError::NoForce { ship } => format!("{} has no Force", n(ship)),
        RuleError::FirstPlayerDecided => "the first player of this round is already rolled".into(),
        RuleError::Pending { ship } => {
            use icewing_core::rules::ability::{Wait, choice_target};
            if let Some(frame) = state.abilities.runs.last()
                && frame.src.ship == ship
                && let Some((who, wait)) = &frame.wait
                && let Some(current) = match wait {
                    Wait::YesNo(_) => frame.ctx.each,
                    Wait::Option(_) => choice_target(state, *who),
                    Wait::Action { .. } => icewing_core::rules::coordinate_action(state)
                        .map(|(_, target)| target),
                    _ => None,
                }
            {
                format!("{} · decision pending", ship_label(state, current))
            } else {
                format!("resolve the pending step of {} first", n(ship))
            }
        }
        RuleError::NotInArc { ship, target } => {
            format!(
                "{} is not in the arc of this weapon of {}",
                n(target),
                n(ship)
            )
        }
        RuleError::OutOfRange { ship, target } => {
            format!(
                "{} is out of range of this weapon of {}",
                n(target),
                n(ship)
            )
        }
        RuleError::NoWeapon { ship } => format!("{} has no such weapon", n(ship)),
        RuleError::Disarmed { ship } => format!("{} is disarmed", n(ship)),
        RuleError::Cloaked { ship } => format!("{} is cloaked", n(ship)),
        RuleError::NoTurret { ship } => format!("{} has no turret arc", n(ship)),
        RuleError::StressLocked { ship } => format!("{} cannot remove stress tokens", n(ship)),
        RuleError::ManeuverSkipped { ship } => {
            format!("{} skipped its execute maneuver step", n(ship))
        }
        RuleError::ActionRequired { ship } => {
            format!("{} must perform an action or choose Skip action", n(ship))
        }
        RuleError::Stressed { ship } => format!("{} is stressed: no actions", n(ship)),
        RuleError::ActionRepeated { ship } => {
            format!("{} already performed this action this round", n(ship))
        }
        RuleError::Ionized { ship } => format!("{} is ionized: focus only", n(ship)),
        RuleError::ActionOutOfRange { target, .. } => {
            let name = if let Some(d) = state.devices.token(target) {
                format!("{} #{}", d.kind.name(), d.id)
            } else if let Some(o) = state.obstacles.tokens.iter().find(|o| o.id == target) {
                obstacle_key(&o.xws)
            } else {
                n(target)
            };
            format!("{name} is out of range for this action")
        }
        RuleError::AttackInProgress => "finish the attack first".into(),
        RuleError::NoAttack => "no attack in progress".into(),
        RuleError::NotYourDiceStep => "this attack step belongs to the other player".into(),
        RuleError::WrongAttackStep => "not allowed in this attack step".into(),
        RuleError::WrongDiceCount { expected } => format!("wrong number of dice ({expected})"),
        RuleError::DamageMismatch { hits, crits } => {
            format!("damage must match the result ({hits} hit, {crits} crit)")
        }
        RuleError::CannotModify { reason } => mod_denied(reason).into(),
        RuleError::ShipDestroyed { ship } => format!("ship #{ship} is destroyed"),
        RuleError::WeaponRequirement { target, need, .. } => {
            let mut what = Vec::new();
            if need.lock {
                what.push(format!("a lock on ship #{target}"));
            }
            if need.focus {
                what.push("a focus token".to_string());
            }
            if need.calculate {
                what.push("a calculate token".to_string());
            }
            format!("this weapon needs {}", what.join(" or "))
        }
        RuleError::CannotPayWeapon { cost, .. } => {
            format!("not enough charges for this weapon ({cost} needed)")
        }
        RuleError::TurretRestricted { ship } => {
            format!("a card restricts this turret direction for {}", n(ship))
        }
        RuleError::TurretUnchanged { ship } => {
            format!("choose a different turret arc for {}", n(ship))
        }
        RuleError::CloserTargetRequired { .. } => "Closest valid attack range required".into(),
        RuleError::GameOver => "Game over".into(),
        RuleError::ProtonShot(reason) => reason.to_string(),
        RuleError::MissionStrike(reason) => reason.to_string(),
        RuleError::HostOnly => "The host chooses the mission".into(),
        RuleError::ChooseMission => "The host must choose an XWA mission first".into(),
        RuleError::InvalidObjectives => "Invalid objective score for this mission or round".into(),
        RuleError::InvalidSlam { .. } => "SLAM needs an action and the same dial speed".into(),
        RuleError::TallonOverlap => "That position overlaps a ship. Choose another Tallon Roll position to complete the maneuver.".into(),
        RuleError::OverlapAction { ship } => format!(
            "{} cannot perform this action after overlapping a ship",
            n(ship)
        ),
        RuleError::PlaceObjectives => "place all objectives before leaving setup".into(),
        RuleError::ObstacleSelection => "choose three different obstacles before placement".into(),
        RuleError::ObstacleTurn => "you cannot place this obstacle now".into(),
        RuleError::ObstacleEdge => "stay beyond range 2 of every edge".into(),
        RuleError::ProtectedFromLock => "a card on the target prevents acquiring a lock".into(),
        RuleError::ObstacleShipRange => "stay beyond range 2 of all ships".into(),
        RuleError::ObstacleRange => "stay beyond range 1 of other obstacles".into(),
        RuleError::ObstacleOverlap => "an obstacle cannot overlap an objective or ship".into(),
        RuleError::PlaceObstacles => "finish placing all six obstacles".into(),
        RuleError::OnObstacle => "a ship on an obstacle cannot attack".into(),
        RuleError::DeviceUsed => "this ship already placed a device or decloaked this phase".into(),
        RuleError::ChooseDeviceTarget => "choose a valid target for the detonation".into(),
        RuleError::DeviceOffBoard => "the whole device must fit on the mat".into(),
        RuleError::TeamEnemyAtZero => {
            "An enemy ship at range 0 prevents the team from attacking".into()
        }
        RuleError::ReservePlacement => {
            "Place the reinforcement in its allowed area before continuing".into()
        }
        RuleError::DockDenied => "Check the carrier title, docking range and timing".into(),
        RuleError::DeployDenied => "Check the phase, carrier guides and shuttle dial".into(),
        RuleError::EmergencyRequired => "Resolve the emergency deployment first".into(),
        RuleError::MustDock => "Nashtah Pup must start docked with Hound's Tooth".into(),
        RuleError::PlaceBuoys => "Place both sensor buoys before deploying ships".into(),
        RuleError::BuoyTurn => "The first player places both sensor buoys first".into(),
        RuleError::BuoyEdge => "The entire sensor buoy must be beyond range 2 of every edge".into(),
        RuleError::DeviceTemplate => {
            "invalid or repeated template · click the modifier again to clear it".into()
        }
        RuleError::NotCloaked => "decloaking requires a cloak token".into(),
        RuleError::GasCloud => "a ship in gas or electro-chaff cannot lock or be locked".into(),
        RuleError::DeployEdge => "keep the whole base within range 1 of your edge".into(),
        RuleError::DeployOverlap => "the base overlaps another ship".into(),
        RuleError::DeployReserveObstacle => "deploy Boba Fett at range 0 of an obstacle".into(),
        RuleError::DeployReserveEnemy => "place the ship beyond range 3 of every enemy ship".into(),
        RuleError::DeployOwner => "deploy only your own ships".into(),
        RuleError::DeployTurn => {
            "deploy in ascending initiative, breaking ties in player order".into()
        }
        RuleError::SatelliteTurn => "it is the other player's turn to place an objective".into(),
        RuleError::SatelliteRange => "range 3 from #0, beyond 2 from other objectives".into(),
        RuleError::SatelliteEdge => "place on the mat at range 2–4 of the required edge".into(),
        RuleError::ScrambleDenied => "Scramble needs an action at range 0–1 from round 2".into(),
        RuleError::NotGranted { ship } => {
            format!("this ability does not grant {} that action", n(ship))
        }
        RuleError::ActionStepClosed { ship } => format!("{} has no action at this step", n(ship)),
        RuleError::ManualEdit => "Only an action or a card effect can make that change".into(),
        RuleError::RollResolved => "A revealed roll cannot be undone".into(),
        RuleError::DialRequired => "Use the maneuver on the revealed dial".into(),
        RuleError::ActionSource { ship } => format!(
            "{} needs a matching action, color and linked sequence",
            n(ship)
        ),
        RuleError::BlitzwingSquads => "Blitzwing requires exactly two XWA ships worth 25 points per side.".into(),
        RuleError::SquadsRequired => SQUADS_REQUIRED.into(),
        RuleError::SupportRequired => "Both players must confirm the same card support settings.".into(),
        RuleError::SquadsRevealed => "A revealed squad cannot be withdrawn".into(),
        RuleError::CacheDenied => {
            "this cache action requires your action step from round 2 and a valid target".into()
        }
        RuleError::ChooseKnowledge => {
            "the scorer must choose a ship to lose Ancient Knowledge".into()
        }
        RuleError::PlaceCache => "the opponent must place the supply cache at range 1".into(),
        RuleError::Towing => "a ship towing a cache cannot do that".into(),
        RuleError::CannotJettison => "jettison at the end of the towing ship's activation".into(),
        RuleError::SensorsDamaged { ship } => {
            format!("ship #{ship} has Damaged Sensor Array: focus only")
        }
    }
}

/// Krótki powód odrzucenia modyfikacji kości (krok 12b.3; toast).
pub fn mod_denied(r: ModDenied) -> &'static str {
    match r {
        ModDenied::WrongStep => "not in this dice step",
        ModDenied::NoToken => "no such token",
        ModDenied::NoForce => "no Force left",
        ModDenied::NoMatchingDie => "no matching dice to change",
        ModDenied::AlreadyRerolled => "each die can be rerolled only once",
        ModDenied::RangeZero => "range 0: the attacker cannot modify dice",
        ModDenied::NoDice => "select the dice to reroll",
        ModDenied::NotAModifier => "this token does not change dice",
        ModDenied::BadDice => "invalid dice selection",
        ModDenied::BlindedPilot => "Blinded Pilot: attack dice only with Force",
        ModDenied::Locked => "these dice cannot be modified in this attack",
        ModDenied::NoKnowledge => "this ship does not have Ancient Knowledge",
        ModDenied::SelectOneDie => "select exactly one die",
        ModDenied::CannotSpend => "a card effect prevents spending this token",
    }
}

/// Statek w tekstach zasad: nazwa pilota i inicjatywa ("Luke Skywalker (5)"), jak w kolejce
/// i konsoli; statek testowy bez karty: [`ship_label`]; statku już nie ma: "ship #3".
pub fn ship_ref(state: &GameState, id: ObjectId) -> String {
    match state.ship(id) {
        Some(s) if s.card.is_some() => format!(
            "{} ({})",
            s.name,
            icewing_core::rules::initiative(state, id)
        ),
        Some(_) => ship_label(state, id),
        None => format!("ship #{id}"),
    }
}

// --- Miarki i łuki (etap 11) -----------------------------------------------------------------

pub const MEASURE_HINT: &str = "Both players see this firing arc and its range bands.";
pub const MEASURE_FULL_HINT: &str = "Only you see the full range circles.";
/// Rząd obrotu wieżyczki w zakładce `Attack` (P-D8).
pub const TURRET: &str = "Turret";
pub const RULER: &str = "Ruler";
pub const RULER_HINT: &str = "Free ruler: click two points on the table.";
pub const EDGE_RULER: &str = "Edge ruler";
pub const EDGE_RULER_HINT: &str = "Range 1-3 ruler: click near a mat edge.";
pub const SHOW_OPPONENT: &str = "Show opponent";
pub const SHOW_OPPONENT_HINT: &str =
    "Draw the measured lines on your opponent's screen for a few seconds.";
pub const CLEAR: &str = "Clear";
pub const RULER_PICK_FIRST: &str = "Click the first point (Esc cancels).";
pub const RULER_PICK_SECOND: &str = "Click the second point (Esc cancels).";
pub const EDGE_RULER_PICK: &str = "Click near a mat edge (Esc cancels).";
pub const OBSTRUCTED: &str = "obstructed";
pub const BEYOND: &str = "beyond";
pub const WEAPON_AUTO: &str = "Auto";
pub const WEAPON_AUTO_HINT: &str = "Use the first primary weapon with the target in arc and range.";

/// Kierunek wieżyczki.
pub fn turret_name(f: TurretFacing) -> &'static str {
    match f {
        TurretFacing::Front => "front",
        TurretFacing::Right => "right",
        TurretFacing::Rear => "rear",
        TurretFacing::Left => "left",
    }
}

/// Broń statku do pokazania: `primary (Front Arc 3)` albo `Proton Torpedoes (Front Arc 4)`.
pub fn weapon_label(state: &GameState, ship: ObjectId, w: Weapon) -> String {
    let Some(card) = state.ship(ship).and_then(|s| s.card.as_ref()) else {
        return "primary weapon".into();
    };
    match w {
        Weapon::Primary { arc } => card.attacks.get(usize::from(arc)).map_or_else(
            || "primary weapon".into(),
            |a| format!("primary ({} {})", a.arc, a.value),
        ),
        Weapon::Card { card: i } => card.upgrades.get(usize::from(i)).map_or_else(
            || "special weapon".into(),
            |u| match &u.attack {
                Some(a) => format!("{} ({} {})", u.card.name, a.arc, a.value),
                None => u.card.name.clone(),
            },
        ),
    }
}

fn dice_note(n: DiceNote) -> String {
    match n {
        DiceNote::CloseRange => "+1 attack die at range 1",
        DiceNote::LongRange => "+1 defense die at range 3",
        DiceNote::Obstructed => "+1 defense die, obstructed",
        DiceNote::Deplete => "-1 attack die, deplete",
        DiceNote::Strain => "-1 defense die, strain",
        DiceNote::Cloak => "+2 defense dice, cloaked",
        DiceNote::Tractor => "-1 defense die, tractored",
        DiceNote::WeaponsFailure => "-1 attack die, Weapons Failure",
        DiceNote::CardAttack(delta) | DiceNote::CardDefense(delta) => {
            let side = if matches!(n, DiceNote::CardAttack(_)) {
                "attack"
            } else {
                "defense"
            };
            let unit = if delta.unsigned_abs() == 1 {
                "die"
            } else {
                "dice"
            };
            return format!("{delta:+} {side} {unit} from cards");
        }
        DiceNote::StructuralDamage => "-1 defense die, Structural Damage",
    }
    .into()
}

/// Wiersz dziennika deklaracji ataku z liczbą kości policzoną przez rdzeń (etap 11).
pub fn engaged_line(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    dice: &Option<AttackDice>,
) -> String {
    let head = format!(
        "{} attacks {}",
        ship_label(state, ship),
        ship_label(state, target)
    );
    let Some(d) = dice else {
        return head;
    };
    let mut extra: Vec<String> = d.notes.iter().map(|n| dice_note(*n)).collect();
    if d.bullseye {
        extra.push("in bullseye".into());
    }
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!(" ({})", extra.join(", "))
    };
    format!(
        "{head} with {} at range {}: {} attack {}, {} defense {}{extra}",
        weapon_label(state, ship, d.weapon),
        d.range,
        d.attack,
        if d.attack == 1 { "die" } else { "dice" },
        d.defense,
        if d.defense == 1 { "die" } else { "dice" },
    )
}

// --- Wskazywanie (krok 10b.5) ----------------------------------------------------------------

pub const POINT_SHIP: &str = "Point at this ship";
pub const POINT_SHIP_HINT: &str =
    "Highlight this ship for your opponent for a few seconds (same as Alt + click on it).";

// --- Zdolności kart i manewry zamienne (krok 10c.4) ---------------------------------------

pub const SPEND_CHARGE: &str = "Spend charge";
pub const SPEND_CHARGE_HINT: &str = "Spend 1 charge of this card (the log names the card).";
pub const SPEND_FORCE: &str = "Spend Force";
pub const SPEND_FORCE_HINT: &str = "Spend 1 Force of this ship (the log names the card).";
pub const USE_ABILITY: &str = "Use";
pub const USE_ABILITY_HINT: &str = "Announce this ability in the log. Apply its effects by hand.";

// --- Akcje statku i żetony (krok 12a) --------------------------------------------------------

pub const ACTIONS: &str = "Actions";
pub const NO_RELOAD_CARD: &str = "No torpedo, missile or device card to reload.";
pub const NO_TOKENS: &str = "No tokens.";
pub const JAM_TITLE: &str = "Jam: choose a token";
pub const JAM_NOTHING: &str = "Nothing to remove";

/// Treść okna wyboru po zagłuszeniu.
pub fn jam_prompt(ship: &str) -> String {
    format!("{ship} is jammed. Choose one green token or lock it loses (with one jam token):")
}

/// Moment z `abilities.json` (`when`) jako tekst dla gracza.
fn moment_label(m: &str) -> &str {
    match m {
        "GameSetup" => "setup",
        "RoundStart" => "start of the round",
        "SystemPhase" => "System Phase",
        "ActivationStart" => "start of activation",
        "DialRevealed" => "after revealing the dial",
        "BeforeManeuver" => "before the maneuver",
        "CheckDifficulty" => "check difficulty",
        "AfterManeuver" => "after the maneuver",
        "ActionStep" => "action step",
        "ActionPerformed" => "after an action",
        "TokenOrCardChanged" => "when a token or card changes",
        "EngagementStart" => "start of the Engagement Phase",
        "AttackDeclared" => "attack declared",
        "DiceModification" => "modify dice",
        "NeutralizeResults" => "neutralize results",
        "DamageDealt" => "damage",
        "AttackEnd" => "after the attack",
        "ShipDestroyed" => "a ship is destroyed",
        "Device" => "devices",
        "EndPhase" => "End Phase",
        other => other,
    }
}

/// Tekst po najechaniu na przycisk zdolności z `abilities.json`: skutki, moment, uwaga.
pub fn ability_hint(ops: &[AbilityOp], when: Option<&str>, note: Option<&str>) -> String {
    let mut lines = Vec::new();
    if !ops.is_empty() {
        let list: Vec<String> = ops.iter().map(ability_op).collect();
        lines.push(format!("Effect: {}", list.join(", ")));
    }
    if let Some(w) = when {
        lines.push(format!("When: {}", moment_label(w)));
    }
    if let Some(n) = note {
        lines.push(n.to_string());
    }
    lines.join("\n")
}

/// Nagłówek listy manewrów zamiennych w `Other maneuver`.
pub fn instead_of(m: &Maneuver) -> String {
    format!("Instead of {}:", maneuver(m))
}

pub const INSTEAD_OF_HINT: &str = "Maneuvers your cards allow instead of the revealed one. \
Pay any cost (charge, Force, tokens) by hand.";

/// Tekst po najechaniu na manewr zamienny.
pub fn maneuver_choice_hint(card: &str, d: Difficulty) -> String {
    format!("{} maneuver, from {card}", difficulty_name(d))
}

// --- Konsola statku (krok UI.4) ---------------------------------------------------------------

pub const TAB_FLY: &str = "Fly";
pub const TAB_ATTACK: &str = "Attack";
pub const TAB_TOKENS: &str = "Tokens";
pub const TAB_MEASURE: &str = "Measure";
pub const TAB_MORE: &str = "More";
pub const PICK_SHIP_TARGET: &str = "Click a ship on the table (Esc cancels).";
pub const PICK_LOCK_TARGET: &str = "Click a ship, obstacle or device (Esc cancels).";
pub const LOCK_OVERLAP: &str = "Which object did you click?";
pub const NO_TARGET_SHIP: &str = "There is no other ship to target.";
pub const REINFORCE_FORE: &str = "Fore";
pub const REINFORCE_AFT: &str = "Aft";
pub const ALL_ACTIONS: &str = "All actions";
pub const ALL_ACTIONS_HINT: &str = "For card effects that grant an action (white).";
pub const WEAPONS: &str = "Weapons";
pub const TOKENS_ON_SHIP: &str = "On this ship";
pub const HIDE_OPP_SQUAD: &str = "Hide the opponent's squad";
pub const SHOW_OPP_SQUAD: &str = "Show the opponent's squad";
pub const HIDE_SHIP_CONTROLS: &str = "Collapse ship controls";
pub const SHOW_SHIP_CONTROLS: &str = "Expand ship controls";

/// Podpowiedź plakietki inicjatywy w konsoli.
pub fn initiative_tip(init: u8) -> String {
    format!("Initiative {init}")
}

/// Pierwsza litera wielka ("focus" -> "Focus").
pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Żeton namierzenia na statku: na kogo.
pub fn target_label(names: &PlayerNames, state: &GameState, target: ObjectId) -> String {
    if let Some(d) = state.devices.token(target) {
        device_label(names, d)
    } else if state.obstacles.on_table(target) {
        obstacle_name(names, state, target)
    } else {
        ship_label(state, target)
    }
}

pub fn lock_on(names: &PlayerNames, state: &GameState, target: ObjectId) -> String {
    let target = token_holder(names, state, target);
    format!("Lock on {target}")
}

fn token_holder(names: &PlayerNames, state: &GameState, id: ObjectId) -> String {
    let label = target_label(names, state, id);
    match state.squad_ship(id) {
        Some(ship) => format!("{} · {label}", names.get(ship.owner)),
        None => label,
    }
}

/// Obie połówki namierzenia odnoszą się do tego samego źródła i celu.
pub fn token_tip(names: &PlayerNames, state: &GameState, owner: ObjectId, token: Token) -> String {
    let source = token_holder(names, state, owner);
    match token {
        Token::Lock { target } => format!("{}\nFrom {source}", lock_on(names, state, target)),
        _ => format!("{}\n{source}", capitalize(&token_name(&token))),
    }
}

pub fn counter_name(c: Counter) -> &'static str {
    match c {
        Counter::Hull => HULL,
        Counter::Shields => SHIELDS,
        Counter::Charges | Counter::UpgradeCharges(_) => "Charges",
        Counter::Force => "Force",
    }
}

pub const CARD_ROLL: &str = "Card roll";
pub const COMBAT_DONE: &str = "Done";
pub const APPLY_DAMAGE: &str = "Apply damage";
pub fn combat_range(range: u8) -> String {
    format!("RANGE {range}")
}
pub fn combat_step(step: icewing_core::state::AttackStep) -> &'static str {
    use icewing_core::state::AttackStep::*;
    match step {
        ExtraAttack(_) => "Roll extra attack dice",
        ExtraDefense(_) => "Roll extra defense dice",
        RollAttack => "Roll attack dice",
        RollDefense => "Roll defense dice",
        DefenderModifiesAttack | AttackerModifiesAttack => "Modify attack",
        AttackerModifiesDefense | DefenderModifiesDefense => "Modify defense",
        AttackerBeforeNeutralize | DefenderBeforeNeutralize => "Before neutralization",
        DefenderNeutralizing => "Neutralizing results",
        AttackerAfterNeutralize | DefenderAfterNeutralize => "After neutralization",
        Damage => "Resolving damage",
    }
}
pub fn combat_unpaired(r: &icewing_core::state::AttackResult) -> String {
    format!("{} hit · {} crit · {} evade", r.hits, r.crits, r.evades)
}
pub fn combat_result(r: &icewing_core::state::AttackResult) -> String {
    if let Some((tok, n)) = r.tokens {
        format!("{n} × {}", token_name(&tok))
    } else {
        format!("{} hit · {} crit", r.hits, r.crits)
    }
}

pub const MANUAL_TOOLS: &str = "Manual tools";
pub const REPAIR_CARD: &str = "Repair";
pub const REPAIR_CHOOSE: &str = "Choose damage to repair";
pub const REPAIR_FACEDOWN: &str = "Facedown damage";
pub fn repair_random(n: u32) -> String {
    format!("Draw 1 of {n} facedown cards")
}
pub const HITS: &str = "Hits";
pub const CRITS: &str = "Crits";
pub fn damage_summary(total: usize, up: usize) -> String {
    format!("Damage {total}  ·  {up} faceup")
}
pub fn damaged_name(name: &str, ship: &icewing_core::state::Ship) -> String {
    if ship.damage.is_empty() {
        return name.to_owned();
    }
    let up = ship.damage.iter().filter(|c| c.faceup).count();
    if up == 0 {
        format!("{} dmg · {name}", ship.damage.len())
    } else {
        format!("{} dmg ({up}!) · {name}", ship.damage.len())
    }
}

pub const CARD_YES: &str = "Yes";
pub const CARD_NO: &str = "No";
pub const CARD_PICK_OBJECT: &str = "Select an object on the table";
pub fn card_pick(min: u8, max: u8) -> String {
    match (min, max) {
        (1, 1) => "Select a ship on the table".into(),
        (0, 1) => "Select a ship or confirm without one".into(),
        _ if min == max => format!("Select {min} ships on the table"),
        _ => format!("Select {min}–{max} ships on the table"),
    }
}
pub const REMOVE_TARGET: &str = "Remove from selection";
pub fn pay_charges(n: u8) -> String {
    if n == 1 {
        "Spend 1 charge from a card".into()
    } else {
        format!("Spend {n} charges from one card")
    }
}
pub fn selected_ships(n: usize, max: u8) -> String {
    format!("Selected {n} of {max}")
}
pub const CARD_CONFIRM: &str = "Confirm";
pub const CARD_ACTION: &str = "Perform an action";
pub const CARD_ATTACK: &str = "Perform a bonus attack";
pub const CARD_TOKEN: &str = "Choose a token";
pub const CARD_PAY: &str = "Pay with";
pub const CARD_HIDE_ILLICIT: &str = "Choose a facedown illicit upgrade";
pub const CARD_REVEAL_ILLICIT: &str = "Reveal and equip";
pub const CARD_REVEAL: &str = "Reveal condition";
pub const CARD_SECRET_MISSING: &str = "Missing local secret for this card";
pub const CARD_SECRET_FAILED: &str = "Could not save this facedown card. Check the game log.";
pub const CARD_FACEDOWN: &str = "Facedown condition";
pub fn condition_name(key: &str) -> &str {
    match key {
        "youshouldthankme" => "You Should Thank Me",
        "youdbettermeanbusiness" => "You’d Better Mean Business",
        _ => key,
    }
}
pub fn private_condition(key: &str) -> String {
    format!("{} · Facedown", condition_name(key))
}
pub const CARD_SECRET: &str = "Secret condition";
pub fn card_token(st: &GameState, id: ObjectId, slot: CardSlot, t: &Token, n: u16) -> String {
    format!("{} · {} × {n}", card_name(st, id, slot), token_name(t))
}
pub fn card_reroll(min: u8, max: u8) -> String {
    let count = if min == 0 {
        format!("up to {max}")
    } else if min == max {
        max.to_string()
    } else {
        format!("{min}–{max}")
    };
    format!("Reroll selected dice ({count})")
}

#[cfg(test)]
mod tests {
    use icewing_core::geometry::Pose;
    use icewing_core::rules::{ManeuverRun, STRESS_MANEUVER};
    use icewing_core::state::GameId;

    use super::*;

    #[test]
    fn journal_names_each_dealt_or_exposed_crit_and_keeps_facedown_cards_private() {
        use icewing_core::state::DamageKind;

        let mut st = GameState::new(GameId([0; 16]));
        let spawn = Action::SpawnTestShip {
            owner: PlayerId::Guest,
            size: BaseSize::Small,
            pose: Pose::default(),
            name: "Scout".into(),
        };
        icewing_core::reducer::apply(&mut st, PlayerId::Guest, &spawn).unwrap();
        let lines = |event| {
            describe(
                &PlayerNames::default(),
                &st,
                PlayerId::Host,
                &Action::RollReveal {
                    roll: 1,
                    seed_a: [0; 32],
                },
                &[event],
            )
        };
        let card = |kind, faceup| DamageCard {
            kind: Some(kind),
            faceup,
        };
        let dealt = lines(Event::DamageSuffered {
            roll: 1,
            ship: 1,
            hits: 1,
            crits: 3,
            shields_lost: 0,
            replaced: 0,
            cards: vec![
                card(DamageKind::ConsoleFire, false),
                card(DamageKind::FuelLeak, true),
                card(DamageKind::DirectHit, true),
                card(DamageKind::FuelLeak, true),
            ],
        });
        assert!(dealt[0].1.ends_with("1 facedown, 3 faceup"));
        assert!(!dealt.iter().any(|(_, text)| text.contains("Console Fire")));
        assert_eq!(
            &dealt[1..],
            &[
                (LineKind::Crit, "Crit · Fuel Leak → #1 Scout".into()),
                (LineKind::Crit, "Crit · Direct Hit! → #1 Scout".into()),
                (LineKind::Crit, "Crit · Fuel Leak → #1 Scout".into()),
            ]
        );
        let expose = |kind| {
            lines(Event::DamageCardExposed {
                roll: 1,
                ship: 1,
                card: Some(0),
                kind,
            })
        };
        assert_eq!(
            expose(Some(DamageKind::ConsoleFire)),
            vec![(
                LineKind::Crit,
                "Crit revealed · Console Fire → #1 Scout".into()
            )]
        );
        assert_eq!(expose(None)[0].0, LineKind::Action);
        let shields = lines(Event::DamageSuffered {
            roll: 1,
            ship: 1,
            hits: 0,
            crits: 1,
            shields_lost: 1,
            replaced: 0,
            cards: vec![],
        });
        assert_eq!(shields.len(), 1);
        assert_eq!(shields[0].0, LineKind::Action);
        assert!(shields[0].1.ends_with("1 shield, no cards"));
    }

    #[test]
    fn movement_toast_explains_struts_closing_even_after_a_partial_move() {
        let mut st = GameState::new(GameId([0; 16]));
        let spawn = Action::SpawnTestShip {
            owner: PlayerId::Host,
            size: BaseSize::Small,
            pose: Pose::default(),
            name: "Hyena".into(),
        };
        icewing_core::reducer::apply(&mut st, PlayerId::Host, &spawn).unwrap();
        let mut card = crate::testships::test_card("Hyena", 1, &["Front Arc"]);
        card.upgrades.push(
            ron::from_str(
                r#"(card: (xws: "landingstruts", name: "Landing Struts"),
                slot: "Configuration", points: 0, charges: 0, dual: true)"#,
            )
            .unwrap(),
        );
        st.ships.get_mut(&1).unwrap().card = Some(card);
        let flip = |side_b| Event::CardFlipped {
            ship: 1,
            card: 0,
            side_b,
        };
        let moved = Event::Moved {
            ship: 1,
            from: Pose::default(),
            to: Pose::new(0, 10_000, 0),
            kind: MoveKind::Partial { part: 154 },
            movement: Maneuver::straight(2).into(),
            bumped: vec![10],
            crossed: Vec::new(),
            touched: vec![10001],
            maneuver: Some(ManeuverRun {
                maneuver: Maneuver::straight(2),
                difficulty: Difficulty::Blue,
                replaced: None,
            }),
        };
        assert_eq!(movement_toast(&st, &moved), None);
        assert_eq!(movement_toast(&st, &flip(true)), None);
        let text = movement_toast(&st, &flip(false)).unwrap();
        assert_eq!(text, "Landing Struts closed · #1 Hyena");
        let lines = describe(
            &PlayerNames::default(),
            &st,
            PlayerId::Host,
            &Action::ExecuteManeuver {
                ship: 1,
                maneuver: Maneuver::straight(2),
            },
            &[moved, flip(false)],
        );
        assert!(lines.contains(&(LineKind::Alert, text)));
    }

    #[test]
    fn describe_shows_replaced_maneuver_and_end_phase_summary() {
        let state = GameState::new(GameId([0; 16]));
        let moved = Event::Moved {
            ship: 1,
            from: Pose::new(0, 0, 0),
            to: Pose::new(0, 80_000, 0),
            kind: MoveKind::Full,
            movement: STRESS_MANEUVER.into(),
            bumped: Vec::new(),
            crossed: Vec::new(),
            touched: Vec::new(),
            maneuver: Some(ManeuverRun {
                maneuver: STRESS_MANEUVER,
                difficulty: Difficulty::White,
                replaced: Some(Replaced::RedWhileStressed),
            }),
        };
        let action = Action::ExecuteManeuver {
            ship: 1,
            maneuver: Maneuver::straight(5),
        };
        let toast = movement_toast(&state, &moved).unwrap();
        assert_eq!(toast, "Stressed. Red replaced by white 2 straight · #1");
        let lines = describe(
            &PlayerNames::default(),
            &state,
            PlayerId::Host,
            &action,
            &[moved],
        );
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].0, LineKind::Alert);
        assert_eq!(lines[0].1, toast);
        let end = [
            Event::TokensCleared {
                ship: 1,
                tokens: vec![(Token::Focus, 1), (Token::Jam, 2)],
            },
            Event::CounterChanged {
                ship: 1,
                counter: Counter::Force,
                from: 0,
                to: 1,
            },
            Event::CounterChanged {
                ship: 2,
                counter: Counter::Charges,
                from: 1,
                to: 2,
            },
        ];
        let lines = describe(
            &PlayerNames::default(),
            &state,
            PlayerId::Guest,
            &Action::NextPhase,
            &end,
        );
        let texts: Vec<&str> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            texts,
            [
                "End phase: removed tokens: #1 (1 focus, 2 jam)",
                "End phase: recovered: #1 force 0 -> 1; #2 charges 1 -> 2"
            ]
        );
        let used = Event::AbilityUsed {
            ship: 1,
            card: CardSlot::Pilot,
            ops: vec![AbilityOp::CardCharge(-1)],
        };
        let lines = describe(
            &PlayerNames::default(),
            &state,
            PlayerId::Host,
            &Action::NextPhase,
            &[used],
        );
        assert_eq!(lines[0].1, "Host: #1 uses pilot card: -1 charge");
    }

    /// Wszystkie warianty `RuleError`. Dopasowanie bez `_`: nowy wariant w rdzeniu nie
    /// skompiluje się, dopóki nie dostanie tu przykładu (i tekstu w `rule_reason`).
    fn every_rule_error() -> Vec<RuleError> {
        let all = vec![
            RuleError::WrongPhase,
            RuleError::NotYourTurn { ship: 3 },
            RuleError::DialsMissing { count: 2 },
            RuleError::NotActivated { count: 1 },
            RuleError::NotEngaged { count: 1 },
            RuleError::FirstPlayerMissing,
            RuleError::DialNotRevealed { ship: 4 },
            RuleError::UseNextPhase,
            RuleError::NoForce { ship: 5 },
            RuleError::FirstPlayerDecided,
            RuleError::Pending { ship: 6 },
            RuleError::NotInArc { ship: 1, target: 2 },
            RuleError::OutOfRange { ship: 1, target: 2 },
            RuleError::NoWeapon { ship: 1 },
            RuleError::Disarmed { ship: 1 },
            RuleError::Cloaked { ship: 1 },
            RuleError::NoTurret { ship: 1 },
            RuleError::StressLocked { ship: 7 },
            RuleError::ManeuverSkipped { ship: 7 },
            RuleError::ActionRequired { ship: 7 },
            RuleError::Stressed { ship: 7 },
            RuleError::ActionRepeated { ship: 8 },
            RuleError::Ionized { ship: 9 },
            RuleError::ActionOutOfRange { ship: 1, target: 2 },
            RuleError::AttackInProgress,
            RuleError::NoAttack,
            RuleError::NotYourDiceStep,
            RuleError::WrongAttackStep,
            RuleError::WrongDiceCount { expected: 3 },
            RuleError::DamageMismatch { hits: 1, crits: 0 },
            RuleError::CannotModify {
                reason: ModDenied::NoMatchingDie,
            },
            RuleError::ShipDestroyed { ship: 1 },
            RuleError::WeaponRequirement {
                ship: 1,
                target: 2,
                need: icewing_core::squad::AttackReq {
                    lock: true,
                    focus: true,
                    calculate: false,
                },
            },
            RuleError::CannotPayWeapon { ship: 1, cost: 2 },
            RuleError::TurretRestricted { ship: 1 },
            RuleError::TurretUnchanged { ship: 1 },
            RuleError::SensorsDamaged { ship: 1 },
            RuleError::CloserTargetRequired { ship: 1 },
            RuleError::GameOver,
            RuleError::HostOnly,
            RuleError::ChooseMission,
            RuleError::InvalidObjectives,
            RuleError::InvalidSlam { ship: 1 },
            RuleError::TallonOverlap,
            RuleError::OverlapAction { ship: 1 },
            RuleError::PlaceObjectives,
            RuleError::ObstacleSelection,
            RuleError::ObstacleTurn,
            RuleError::ObstacleEdge,
            RuleError::ProtectedFromLock,
            RuleError::ObstacleShipRange,
            RuleError::ObstacleRange,
            RuleError::ObstacleOverlap,
            RuleError::PlaceObstacles,
            RuleError::OnObstacle,
            RuleError::DeviceUsed,
            RuleError::ChooseDeviceTarget,
            RuleError::DeviceOffBoard,
            RuleError::TeamEnemyAtZero,
            RuleError::ReservePlacement,
            RuleError::DockDenied,
            RuleError::DeployDenied,
            RuleError::EmergencyRequired,
            RuleError::MustDock,
            RuleError::PlaceBuoys,
            RuleError::BuoyTurn,
            RuleError::BuoyEdge,
            RuleError::DeviceTemplate,
            RuleError::NotCloaked,
            RuleError::GasCloud,
            RuleError::DeployEdge,
            RuleError::DeployOverlap,
            RuleError::DeployReserveObstacle,
            RuleError::DeployReserveEnemy,
            RuleError::DeployOwner,
            RuleError::DeployTurn,
            RuleError::SatelliteTurn,
            RuleError::SatelliteRange,
            RuleError::SatelliteEdge,
            RuleError::ScrambleDenied,
            RuleError::NotGranted { ship: 1 },
            RuleError::ActionStepClosed { ship: 1 },
            RuleError::ManualEdit,
            RuleError::RollResolved,
            RuleError::DialRequired,
            RuleError::ActionSource { ship: 1 },
            RuleError::BlitzwingSquads,
            RuleError::SquadsRequired,
            RuleError::SupportRequired,
            RuleError::SquadsRevealed,
            RuleError::CacheDenied,
            RuleError::ChooseKnowledge,
            RuleError::PlaceCache,
            RuleError::Towing,
            RuleError::CannotJettison,
        ];
        for e in &all {
            match e {
                RuleError::WrongPhase
                | RuleError::NotYourTurn { .. }
                | RuleError::DialsMissing { .. }
                | RuleError::NotActivated { .. }
                | RuleError::NotEngaged { .. }
                | RuleError::FirstPlayerMissing
                | RuleError::DialNotRevealed { .. }
                | RuleError::UseNextPhase
                | RuleError::NoForce { .. }
                | RuleError::FirstPlayerDecided
                | RuleError::Pending { .. }
                | RuleError::NotInArc { .. }
                | RuleError::OutOfRange { .. }
                | RuleError::NoWeapon { .. }
                | RuleError::Disarmed { .. }
                | RuleError::Cloaked { .. }
                | RuleError::NoTurret { .. }
                | RuleError::StressLocked { .. }
                | RuleError::ManeuverSkipped { .. }
                | RuleError::ActionRequired { .. }
                | RuleError::Stressed { .. }
                | RuleError::ActionRepeated { .. }
                | RuleError::Ionized { .. }
                | RuleError::ActionOutOfRange { .. }
                | RuleError::AttackInProgress
                | RuleError::NoAttack
                | RuleError::NotYourDiceStep
                | RuleError::WrongAttackStep
                | RuleError::WrongDiceCount { .. }
                | RuleError::DamageMismatch { .. }
                | RuleError::CannotModify { .. }
                | RuleError::ShipDestroyed { .. }
                | RuleError::WeaponRequirement { .. }
                | RuleError::CannotPayWeapon { .. }
                | RuleError::TurretRestricted { .. }
                | RuleError::TurretUnchanged { .. }
                | RuleError::SensorsDamaged { .. }
                | RuleError::CloserTargetRequired { .. }
                | RuleError::GameOver
                | RuleError::HostOnly
                | RuleError::ChooseMission
                | RuleError::InvalidObjectives
                | RuleError::InvalidSlam { .. }
                | RuleError::TallonOverlap
                | RuleError::OverlapAction { .. }
                | RuleError::PlaceObjectives
                | RuleError::ObstacleSelection
                | RuleError::ObstacleTurn
                | RuleError::ObstacleEdge
                | RuleError::ProtectedFromLock
                | RuleError::ObstacleShipRange
                | RuleError::ObstacleRange
                | RuleError::ObstacleOverlap
                | RuleError::PlaceObstacles
                | RuleError::OnObstacle
                | RuleError::DeviceUsed
                | RuleError::ChooseDeviceTarget
                | RuleError::DeviceOffBoard
                | RuleError::BuoyTurn
                | RuleError::BuoyEdge
                | RuleError::TeamEnemyAtZero
                | RuleError::ReservePlacement
                | RuleError::DockDenied
                | RuleError::DeployDenied
                | RuleError::EmergencyRequired
                | RuleError::MustDock
                | RuleError::PlaceBuoys
                | RuleError::DeviceTemplate
                | RuleError::NotCloaked
                | RuleError::GasCloud
                | RuleError::DeployEdge
                | RuleError::DeployOverlap
                | RuleError::DeployReserveObstacle
                | RuleError::DeployReserveEnemy
                | RuleError::DeployOwner
                | RuleError::DeployTurn
                | RuleError::SatelliteTurn
                | RuleError::SatelliteRange
                | RuleError::SatelliteEdge
                | RuleError::ScrambleDenied
                | RuleError::NotGranted { .. }
                | RuleError::ActionStepClosed { .. }
                | RuleError::ManualEdit
                | RuleError::RollResolved
                | RuleError::DialRequired
                | RuleError::ActionSource { .. }
                | RuleError::BlitzwingSquads
                | RuleError::SquadsRequired
                | RuleError::SupportRequired
                | RuleError::SquadsRevealed
                | RuleError::CacheDenied
                | RuleError::ChooseKnowledge
                | RuleError::PlaceCache
                | RuleError::Towing
                | RuleError::CannotJettison => {}
            }
        }
        all
    }

    #[test]
    fn rule_reason_for_every_rule_error() {
        let expected = [
            "not allowed in this phase",
            "ship #3 is not up yet (initiative order)",
            "2 ships without a dial",
            "1 ship has not activated",
            "1 ship has not attacked or passed",
            "roll for the first player first",
            "reveal the dial of ship #4 first",
            "the phase changes only with Next phase",
            "ship #5 has no Force",
            "the first player of this round is already rolled",
            "resolve the pending step of ship #6 first",
            "ship #2 is not in the arc of this weapon of ship #1",
            "ship #2 is out of range of this weapon of ship #1",
            "ship #1 has no such weapon",
            "ship #1 is disarmed",
            "ship #1 is cloaked",
            "ship #1 has no turret arc",
            "ship #7 cannot remove stress tokens",
            "ship #7 skipped its execute maneuver step",
            "ship #7 must perform an action or choose Skip action",
            "ship #7 is stressed: no actions",
            "ship #8 already performed this action this round",
            "ship #9 is ionized: focus only",
            "ship #2 is out of range for this action",
            "finish the attack first",
            "no attack in progress",
            "this attack step belongs to the other player",
            "not allowed in this attack step",
            "wrong number of dice (3)",
            "damage must match the result (1 hit, 0 crit)",
            "no matching dice to change",
            "ship #1 is destroyed",
            "this weapon needs a lock on ship #2 or a focus token",
            "not enough charges for this weapon (2 needed)",
            "a card restricts this turret direction for ship #1",
            "choose a different turret arc for ship #1",
            "ship #1 has Damaged Sensor Array: focus only",
            "Closest valid attack range required",
            "Game over",
            "The host chooses the mission",
            "The host must choose an XWA mission first",
            "Invalid objective score for this mission or round",
            "SLAM needs an action and the same dial speed",
            "That position overlaps a ship. Choose another Tallon Roll position to complete the maneuver.",
            "ship #1 cannot perform this action after overlapping a ship",
            "place all objectives before leaving setup",
            "choose three different obstacles before placement",
            "you cannot place this obstacle now",
            "stay beyond range 2 of every edge",
            "a card on the target prevents acquiring a lock",
            "stay beyond range 2 of all ships",
            "stay beyond range 1 of other obstacles",
            "an obstacle cannot overlap an objective or ship",
            "finish placing all six obstacles",
            "a ship on an obstacle cannot attack",
            "this ship already placed a device or decloaked this phase",
            "choose a valid target for the detonation",
            "the whole device must fit on the mat",
            "An enemy ship at range 0 prevents the team from attacking",
            "Place the reinforcement in its allowed area before continuing",
            "Check the carrier title, docking range and timing",
            "Check the phase, carrier guides and shuttle dial",
            "Resolve the emergency deployment first",
            "Nashtah Pup must start docked with Hound's Tooth",
            "Place both sensor buoys before deploying ships",
            "The first player places both sensor buoys first",
            "The entire sensor buoy must be beyond range 2 of every edge",
            "invalid or repeated template · click the modifier again to clear it",
            "decloaking requires a cloak token",
            "a ship in gas or electro-chaff cannot lock or be locked",
            "keep the whole base within range 1 of your edge",
            "the base overlaps another ship",
            "deploy Boba Fett at range 0 of an obstacle",
            "place the ship beyond range 3 of every enemy ship",
            "deploy only your own ships",
            "deploy in ascending initiative, breaking ties in player order",
            "it is the other player's turn to place an objective",
            "range 3 from #0, beyond 2 from other objectives",
            "place on the mat at range 2–4 of the required edge",
            "Scramble needs an action at range 0–1 from round 2",
            "this ability does not grant ship #1 that action",
            "ship #1 has no action at this step",
            "Only an action or a card effect can make that change",
            "A revealed roll cannot be undone",
            "Use the maneuver on the revealed dial",
            "ship #1 needs a matching action, color and linked sequence",
            "Both players must import their squads first",
            "A revealed squad cannot be withdrawn",
            "this cache action requires your action step from round 2 and a valid target",
            "the scorer must choose a ship to lose Ancient Knowledge",
            "the opponent must place the supply cache at range 1",
            "a ship towing a cache cannot do that",
            "jettison at the end of the towing ship's activation",
        ];
        let st = GameState::new(GameId([0; 16]));
        let all = every_rule_error();
        assert_eq!(all.len(), expected.len());
        for (e, want) in all.iter().zip(expected) {
            assert_eq!(rule_reason(&st, e), want, "{e:?}");
            // Toast po odrzuceniu: tekst reguły po angielsku, bez opisu z rdzenia.
            assert_eq!(
                rejected(&st, &ActionError::Rule(*e)),
                format!("Rules: {want}")
            );
        }
        assert_eq!(
            rule_reason(&st, &RuleError::DialsMissing { count: 1 }),
            "1 ship without a dial"
        );
        assert_eq!(
            rule_reason(&st, &RuleError::NotActivated { count: 3 }),
            "3 ships have not activated"
        );
        assert_eq!(
            rule_reason(&st, &RuleError::NotEngaged { count: 2 }),
            "2 ships have not attacked or passed"
        );
    }

    /// Statek w tekście odmowy: nazwa pilota z inicjatywą, jak w interfejsie (nie numer).
    #[test]
    fn rule_reason_names_ship_by_pilot_and_initiative() {
        let mut st = GameState::new(GameId([0; 16]));
        let spawn = Action::SpawnTestShip {
            owner: PlayerId::Host,
            size: icewing_core::geometry::BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "Luke Skywalker".into(),
        };
        icewing_core::reducer::apply(&mut st, PlayerId::Host, &spawn).unwrap();
        icewing_core::reducer::apply(&mut st, PlayerId::Host, &spawn).unwrap();
        st.ships.get_mut(&1).unwrap().card = Some(crate::testships::test_card(
            "Luke Skywalker",
            5,
            &["Front Arc"],
        ));
        assert_eq!(
            rule_reason(&st, &RuleError::Stressed { ship: 1 }),
            "Luke Skywalker (5) is stressed: no actions"
        );
        assert_eq!(
            rule_reason(&st, &RuleError::NotInArc { ship: 1, target: 2 }),
            "#2 Luke Skywalker is not in the arc of this weapon of Luke Skywalker (5)"
        );
        assert_eq!(
            rejected_action(
                &st,
                &Action::NextPhase,
                &ActionError::Rule(RuleError::NoForce { ship: 9 })
            ),
            "Rules: ship #9 has no Force"
        );
    }

    #[test]
    fn rejected_action_names_the_action_and_phase() {
        let mut state = GameState::new(GameId([0; 16]));
        state.phase = Phase::Planning;
        let wrong = ActionError::Rule(RuleError::WrongPhase);
        let mv = Action::ExecuteManeuver {
            ship: 1,
            maneuver: Maneuver::straight(2),
        };
        assert_eq!(
            rejected_action(&state, &mv, &wrong),
            "Rules: no maneuvers in the Planning phase"
        );
        let pose = Action::SetPose {
            object: 1,
            pose: Pose::new(0, 0, 0),
        };
        assert!(rejected_action(&state, &pose, &wrong).contains("only during setup"));
        let missing = ActionError::Rule(RuleError::DialsMissing { count: 1 });
        assert_eq!(
            rejected_action(&state, &Action::NextPhase, &missing),
            "Rules: 1 ship without a dial"
        );
        assert_eq!(
            rejected_action(&state, &Action::NextPhase, &wrong),
            "Rules: not allowed in this phase"
        );
    }

    #[test]
    fn queue_panel_texts() {
        assert_eq!(
            PlayerNames::default().first(None),
            "First player: not rolled yet"
        );
        assert_eq!(
            PlayerNames::default().first(Some(PlayerId::Guest)),
            "First player: Guest"
        );
        assert_eq!(
            next_phase_hint(Phase::Setup, 0),
            "Go to the Planning phase of round 1"
        );
        assert_eq!(
            next_phase_hint(Phase::Planning, 1),
            "Go to the System phase"
        );
        assert_eq!(
            next_phase_hint(Phase::End, 2),
            "Go to the Planning phase of round 3"
        );
    }
}

#[cfg(test)]
mod nickname_tests {
    use super::*;
    #[test]
    fn nicknames_cannot_break_layout_or_rewrite_chat() {
        let mut names = PlayerNames::default();
        names.set(PlayerId::Host, "  Łu\nka\u{202e}sz  ");
        names.set(PlayerId::Guest, "Nowa");
        assert_eq!(names.get(PlayerId::Host), "Łukasz");
        assert_eq!(names.result(Some(PlayerId::Guest)), "Nowa wins");
        let st = GameState::new(Default::default());
        let chat = Action::Chat {
            text: "P1, P2".into(),
        };
        assert_eq!(
            describe(&names, &st, PlayerId::Host, &chat, &[])[0].1,
            "Łukasz: P1, P2"
        );
        names.set(PlayerId::Guest, "Łukasz");
        assert_eq!(names.get(PlayerId::Host), "Łukasz · Host");
        assert_eq!(names.get(PlayerId::Guest), "Łukasz · Guest");
        names.set(PlayerId::Guest, "Nowa");
        assert_eq!(names.get(PlayerId::Host), "Łukasz");
    }
}
