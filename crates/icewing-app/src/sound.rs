//! Lokalne efekty dźwiękowe. Własne próbki są częścią pliku wykonywalnego.
//! Nie zmieniają paczki, dziennika ani stanu przekazywanego drugiemu graczowi.
use crate::{
    data_update::AppSettings,
    game::{AnimRequest, Flight, Game, Impact, NetSettings, Shot},
    table::{self, Selection, Ship},
    ui2::anim::UiClock,
};
use bevy::{audio::Volume, prelude::*};
use bevy_egui::EguiContexts;
use icewing_core::{
    Event, GameState,
    action::ShipAction,
    geometry::device::DeviceKind,
    state::{Counter, Token},
};

mod local;

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mixer>()
            .add_systems(Startup, load)
            .add_systems(Last, (interface, playback).chain());
    }
}

static MIX: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/local_audio.rs"));

macro_rules! fallback {
    ($file:literal) => {
        $file
    };
    ($file:literal, $original:literal) => {
        $original
    };
}

macro_rules! samples {
    ($($name:ident => $file:literal $(| $original:literal)?),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        enum Clip { $($name),+ }

        const NAMES: &[&str] = &[$($file),+];
        const ORIGINALS: &[&str] = &[$(fallback!($file $(,$original)?)),+];
        const BANK: &[&[u8]] = &[$(include_bytes!(concat!("../assets/audio/", $file, ".ogg"))),+];
    };
}

samples! {
    Fly => "fly", Roll => "roll", Boost => "boost", Whine => "whine",
    Kick => "kick", Servo => "servo", Launch => "launch",
    Laser => "red-laser", Green => "green-laser", Turret => "turret",
    ShieldHit => "shield-hit", ShieldCrit => "shield-crit",
    HullHit => "hull-hit", HullCrit => "hull-crit", Destroy => "destroy",
    Cannon => "cannon-pulse", Ion => "ion-pulse", Barrier => "barrier", Armor => "armor", Blast => "blast",
    Release => "release", Lock => "lock", Select => "select", Confirm => "confirm",
    Deny => "deny", Click => "click",
    Plasma => "plasma", Racer => "racer", Hauler => "hauler",
    Droid => "droid", Pulse => "pulse", Rotor => "rotor",
    TieB => "tie-b" | "whine", TieC => "tie-c" | "whine",
    Interceptor => "interceptor" | "whine", Shadow => "shadow" | "whine",
    Bomber => "bomber" | "whine",
    BruteFO => "ops-heavy" | "bomber", Marauder => "ops-omicron" | "hauler",
    Courier => "ops-shuttle" | "droid", Ace => "ops-racer" | "racer",
    XWingB => "xwing-b" | "plasma", XWingC => "xwing-c" | "plasma",
    YWingB => "ywing-b" | "pulse",
    FalconA => "falcon-a" | "hauler", FalconB => "falcon-b" | "hauler",
    FalconC => "falcon-c" | "hauler",
    FiresprayA => "firespray-a" | "fly", FiresprayB => "firespray-b" | "fly",
    Quad => "falcon-gun" | "turret", Slave => "slave-gun" | "red-laser",
    Heavy => "heavy-gun" | "cannon-pulse", DroidGun => "droid-gun" | "red-laser",
    IonGun => "ion-gun" | "ion-pulse", Proton => "proton" | "launch",
    Ionize => "ion" | "barrier", Seismic => "seismic" | "blast",
    Bomb => "bomb" | "blast", Mine => "mine" | "blast",
    MediumBlast => "destroy-a" | "destroy", SmallBlast => "destroy-b" | "destroy",
    LargeBlast => "destroy-c" | "destroy",
    Die => "dice-one", Pair => "dice-two", Dice => "dice", DieTap => "die-tap",
    TokenPlace => "token-place", TokenLift => "token-lift",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundGroup {
    Ships,
    Bombs,
    Dice,
    Tokens,
    Interface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CueRole {
    Effect,
    Preview,
    TimeUp,
}

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    clip: Clip,
    group: SoundGroup,
    role: CueRole,
    level: f32,
    speed: f32,
    delay: f32,
}

impl Cue {
    fn new(clip: Clip, level: f32, speed: f32) -> Self {
        Self {
            clip,
            group: match clip {
                Clip::Select | Clip::Confirm | Clip::Deny | Clip::Click => SoundGroup::Interface,
                Clip::Bomb | Clip::Mine | Clip::Seismic | Clip::Ionize => SoundGroup::Bombs,
                Clip::Die | Clip::Pair | Clip::Dice | Clip::DieTap => SoundGroup::Dice,
                Clip::TokenPlace | Clip::TokenLift | Clip::Lock => SoundGroup::Tokens,
                _ => SoundGroup::Ships,
            },
            role: CueRole::Effect,
            level,
            speed,
            delay: 0.,
        }
    }

    fn after(mut self, delay: f32) -> Self {
        self.delay = delay;
        self
    }

    pub fn denied() -> Self {
        Self::new(Clip::Deny, 0.40, 0.88)
    }

    fn preview(group: SoundGroup) -> Self {
        let mut cue = match group {
            SoundGroup::Ships => Self::new(Clip::Laser, 0.38, 1.06),
            SoundGroup::Bombs => Self::new(Clip::Bomb, 0.64, 0.96),
            SoundGroup::Dice => dice(3, 0.),
            SoundGroup::Tokens => token_place(),
            SoundGroup::Interface => Self::new(Clip::Confirm, 0.35, 0.92),
        };
        cue.role = CueRole::Preview;
        cue
    }

    fn volume(self, settings: &AppSettings) -> f32 {
        let volume = match self.group {
            SoundGroup::Ships => settings.table_volume,
            SoundGroup::Bombs => settings.bomb_volume(),
            SoundGroup::Dice => settings.dice_volume(),
            SoundGroup::Tokens => settings.token_volume(),
            SoundGroup::Interface => settings.ui_volume,
        };
        let fraction = |v: u8| f32::from(v.min(100)) / 100.;
        self.level * fraction(volume) * fraction(settings.master_volume)
    }
}

pub fn table_ping() -> Cue {
    Cue::new(Clip::Confirm, 0.46, 1.48)
}

/// Krótki, wznoszący się sygnał. Obie próbki podlegają głośności interfejsu.
pub fn chat_notification() -> [Cue; 2] {
    [
        Cue::new(Clip::Select, 0.36, 1.12),
        Cue::new(Clip::Confirm, 0.40, 1.33).after(0.12),
    ]
}

/// One descending alert at the first positive-to-zero transition. Reopening
/// an expired save or receiving a correction to the same clock stays silent.
#[derive(Default)]
struct MatchAlarm {
    game: Option<icewing_core::GameId>,
    armed: bool,
}

impl MatchAlarm {
    fn update(&mut self, id: Option<icewing_core::GameId>, expired: bool) -> bool {
        if self.game != id {
            self.game = id;
            self.armed = id.is_some() && !expired;
            return false;
        }
        expired && std::mem::take(&mut self.armed)
    }
}

fn time_up() -> [Cue; 3] {
    [
        Cue::new(Clip::Confirm, 0.72, 1.24),
        Cue::new(Clip::Confirm, 0.72, 1.24).after(0.27),
        Cue::new(Clip::Confirm, 0.78, 0.78).after(0.55),
    ]
    .map(|cue| Cue {
        role: CueRole::TimeUp,
        ..cue
    })
}

/// Stała barwa i wysokość dla danego kadłuba, niezależnie od pilota.
/// Dłuższy przelot frachtowca przyspieszamy, żeby szczyt ciągu
/// wypadł jeszcze podczas ruchu.
fn engine(xws: &str, base_mm: f32) -> (Clip, f32) {
    match xws {
        "firstordertierbheavy" => (Clip::BruteFO, 0.99),
        "omicronclassattackshuttle" => (Clip::Marauder, 0.94),
        "sheathipedeiclassshuttle" => (Clip::Courier, 1.03),
        "resistanceracer" => (Clip::Ace, 1.13),
        "t65xwing" => (Clip::Plasma, 1.07),
        "t70xwing" => (Clip::Plasma, 1.21),
        "ewing" => (Clip::Plasma, 1.30),
        "rz1awing" => (Clip::Racer, 1.14),
        "rz2awing" => (Clip::Racer, 1.28),
        "fangfighter" | "m3ainterceptor" => (Clip::Racer, 1.02),
        "eta2actis" | "delta7aethersprite" | "delta7baethersprite" => (Clip::Racer, 1.19),
        "nabooroyaln1starfighter" => (Clip::Racer, 1.09),
        "tiefofighter" => (Clip::Whine, 1.04),
        "tielnfighter" | "modifiedtielnfighter" => (Clip::Whine, 1.13),
        "tieininterceptor" | "tiebainterceptor" => (Clip::Interceptor, 1.17),
        "tieddefender" | "tievnsilencer" => (Clip::Whine, 0.98),
        "tieadvancedv1" | "tieadvancedx1" => (Clip::Whine, 1.07),
        "tiesabomber" | "tiesebomber" | "tierbheavy" | "tiecapunisher" => (Clip::Bomber, 0.96),
        "tiephphantom" | "tieskstriker" => (Clip::Shadow, 1.03),
        id if id.starts_with("tie") => (Clip::Whine, 0.93),
        "hyenaclassdroidbomber" => (Clip::Droid, 1.11),
        "vultureclassdroidfighter" => (Clip::Droid, 1.31),
        "droidtrifighter" => (Clip::Droid, 1.42),
        "hmpdroidgunship" => (Clip::Rotor, 1.16),
        "laatigunship" => (Clip::Rotor, 1.02),
        "auzituckgunship" | "ut60duwing" | "gauntletfighter" => (Clip::Rotor, 0.95),
        "btla4ywing" => (Clip::Pulse, 1.06),
        "btlbywing" => (Clip::Pulse, 0.96),
        "btanr2ywing" | "btanr2ywing-wartime" => (Clip::Pulse, 1.16),
        "btls8kwing" | "scurrgh6bomber" | "mg100starfortress" => (Clip::Pulse, 0.89),
        "modifiedyt1300lightfreighter" => (Clip::FalconA, 1.10),
        "customizedyt1300lightfreighter" => (Clip::FalconA, 1.18),
        "scavengedyt1300" => (Clip::FalconA, 1.02),
        "firesprayclasspatrolcraft" => (Clip::FiresprayA, 1.05),
        "aggressorassaultfighter" | "jumpmaster5000" => (Clip::FiresprayA, 0.90),
        "belbullab22starfighter" | "starviperclassattackplatform" => (Clip::Racer, 1.04),
        "vt49decimator" | "vcx100lightfreighter" => (Clip::Hauler, 0.94),
        "lambdaclasst4ashuttle" | "upsilonclasscommandshuttle" => (Clip::Rotor, 0.87),
        _ if base_mm >= 70. => (Clip::Hauler, 1.19),
        _ if base_mm >= 50. => (Clip::Fly, 0.97),
        _ => (Clip::Fly, 1.16),
    }
}

/// Następny przelot tego samego modelu. Bez losowania ze stanu gry.
fn take(motor: Clip, number: usize) -> Clip {
    let variants: &[Clip] = match motor {
        Clip::Whine => &[Clip::Whine, Clip::TieB, Clip::TieC],
        Clip::Plasma => &[Clip::Plasma, Clip::XWingB, Clip::XWingC],
        Clip::Pulse => &[Clip::Pulse, Clip::YWingB],
        Clip::FalconA => &[Clip::FalconA, Clip::FalconB, Clip::FalconC],
        Clip::FiresprayA => &[Clip::FiresprayA, Clip::FiresprayB],
        _ => return motor,
    };
    variants[number % variants.len()]
}

pub fn flight(ship: &Ship, request: &AnimRequest, number: usize) -> impl Iterator<Item = Cue> {
    let chassis = ship.ship.as_deref().unwrap_or_default();
    let (motor, rate) = match table::racer_folder(chassis, ship.pilot.as_deref()) {
        Some("resistanceracer/black") => (Clip::Ace, 0.90),
        Some("resistanceracer/green") => (Clip::Ace, 1.03),
        Some("resistanceracer/red") => (Clip::Ace, 1.20),
        Some("resistanceracer/yellow") => (Clip::Ace, 1.26),
        _ => engine(chassis, ship.base_mm),
    };
    let timing = (1. / request.seconds.max(0.1)).clamp(0.86, 1.20);
    let accent = match request.flight {
        Flight::Cruise => None,
        Flight::Roll(_) => Some((Clip::Roll, 0.46, 1.12)),
        Flight::Boost => Some((Clip::Boost, 0.50, 1.22)),
        Flight::Slam => Some((Clip::Boost, 0.56, 0.95)),
        Flight::Flip => Some((Clip::Roll, 0.40, 0.86)),
        Flight::Decloak => Some((Clip::Barrier, 0.45, 0.74)),
    };
    let level = if accent.is_some() { 0.31 } else { 0.53 };
    std::iter::once(Cue::new(take(motor, number), level, rate * timing))
        .chain(accent.map(|(clip, gain, speed)| Cue::new(clip, gain, speed * timing)))
}

/// Jedna próbka na pulę. Rzut dużą liczbą kości nie sumuje wielu pełnych nagrań.
pub fn dice(count: usize, delay: f32) -> Cue {
    let cue = match count {
        0 | 1 => Cue::new(Clip::Die, 0.48, 1.),
        2 => Cue::new(Clip::Pair, 0.51, 1.),
        _ => Cue::new(Clip::Dice, 0.54, 1.),
    };
    cue.after(delay)
}

pub fn die_tap(delay: f32, strength: f32) -> Cue {
    let strength = strength.clamp(0., 1.);
    Cue::new(Clip::DieTap, 0.24 * strength, 1.15 - 0.24 * strength).after(delay)
}

fn token_place() -> Cue {
    Cue::new(Clip::TokenPlace, 0.39, 1.)
}

/// Jeden gest na wpis w logu, również przy przeniesieniu i sprzątaniu końca rundy.
/// TokenSpent opisuje ten sam wydatek co TokenRemoved. Przy jamie i jonizacji
/// namierzenie może zniknąć jeszcze w tym samym wpisie.
pub fn tokens(events: &[Event]) -> Option<Cue> {
    let mut placed = false;
    let mut lifted = false;
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::TokenAdded {
                ship,
                token: token @ Token::Lock { .. },
                ..
            } => {
                if !events[i + 1..].iter().any(|e| matches!(e,
                    Event::TokenRemoved { ship: s, token: t, count: 0 } if ship == s && token == t
                )) {
                    return Some(Cue::new(Clip::Lock, 0.43, 1.));
                }
            }
            Event::TokenAdded { .. } => placed = true,
            Event::TokenRemoved { .. } => lifted = true,
            Event::TokensCleared { tokens, .. } if !tokens.is_empty() => lifted = true,
            Event::CardTokensChanged { added, .. } => {
                placed |= *added;
                lifted |= !*added;
            }
            Event::FuseChanged { from, fuses, .. } => {
                placed |= fuses > from;
                lifted |= fuses < from;
            }
            Event::CounterChanged {
                counter: Counter::Charges | Counter::UpgradeCharges(_) | Counter::Force,
                from,
                to,
                ..
            } => {
                placed |= to > from;
                lifted |= to < from;
            }
            _ => {}
        }
    }
    if placed {
        Some(token_place())
    } else if lifted {
        Some(Cue::new(Clip::TokenLift, 0.31, 1.10))
    } else {
        None
    }
}

pub fn event(event: &Event, state: &GameState) -> Option<Cue> {
    Some(match event {
        // Rzut o pierwszeństwo nie przechodzi przez tackę 3D.
        Event::FirstPlayerRolled { host, guest, .. } if !host.is_empty() || !guest.is_empty() => {
            dice(host.len() + guest.len(), 0.)
        }
        Event::ActionPerformed {
            action: ShipAction::Reload { .. },
            ..
        } => Cue::new(Clip::Release, 0.42, 0.81),
        Event::CardFlipped { ship, card, .. }
            if state
                .squad_ship(*ship)?
                .card
                .as_ref()?
                .upgrades
                .get(usize::from(*card))?
                .slot
                == "Configuration" =>
        {
            Cue::new(Clip::Servo, 0.50, 0.83)
        }
        Event::TurretRotated { .. } => Cue::new(Clip::Servo, 0.36, 1.13),
        // Płomienie pojawiają się po detonacji Blazer Bomb, bez drugiego zrzutu.
        Event::DevicePlaced { device, .. } if device.kind == DeviceKind::Blaze => return None,
        Event::DevicePlaced { launch, device, .. } => {
            // Tych samych próbek używają też pociski i przeładowanie.
            let mut cue = if *launch {
                Cue::new(Clip::Launch, 0.48, 0.89)
            } else {
                Cue::new(Clip::Release, 0.61, 0.97)
            };
            if device.kind.is_bomb() || device.kind.is_mine() {
                cue.group = SoundGroup::Bombs;
            }
            cue
        }
        Event::DeviceDetonated { device } => match device.kind {
            DeviceKind::IonBomb | DeviceKind::ElectroProtonBomb | DeviceKind::ConnerNet => {
                Cue::new(Clip::Ionize, 0.58, 0.94)
            }
            DeviceKind::SeismicCharge => Cue::new(Clip::Seismic, 0.70, 1.),
            DeviceKind::ClusterMine | DeviceKind::ClusterMineSide | DeviceKind::ProximityMine => {
                Cue::new(Clip::Mine, 0.61, 1.02)
            }
            DeviceKind::ThermalDetonator | DeviceKind::Bomblet => Cue::new(Clip::Bomb, 0.54, 1.21),
            _ => Cue::new(Clip::Bomb, 0.64, 0.96),
        },
        Event::RemoteDestroyed { .. } => Cue::new(Clip::Blast, 0.43, 1.32),
        Event::PhaseChanged { .. } => Cue::new(Clip::Confirm, 0.35, 0.92),
        Event::Undone { applied: true, .. } => Cue::new(Clip::Select, 0.39, 0.76),
        _ => return None,
    })
}

pub fn destruction(rate: f32, delay: f32) -> Cue {
    let clip = if rate < 0.86 {
        Clip::LargeBlast
    } else if rate < 0.99 {
        Clip::MediumBlast
    } else if rate <= 1. {
        Clip::SmallBlast
    } else {
        Clip::Destroy
    };
    Cue::new(clip, 0.62, rate).after(delay)
}

pub fn contact(rock: bool, soft: bool) -> Cue {
    if rock && soft {
        Cue::new(Clip::Kick, 0.19, 0.73)
    } else if rock {
        Cue::new(Clip::Armor, 0.47, 0.78)
    } else {
        Cue::new(Clip::Kick, 0.48, 1.08)
    }
}

/// Jedna próbka na błysk lufy. Drobne odchylenia częstotliwości i siły
/// odróżniają kolejne wystrzały bez losowania i bez zmiany rytmu salwy.
fn gunshot(shot: &Shot, chassis: &str, green: bool, index: usize) -> Cue {
    let weapon = &shot.weapon;
    let (clip, level, speed) = if weapon.starts_with("ion") {
        (Clip::IonGun, 0.42, 1.08)
    } else if weapon.starts_with("ancillaryionweapons") {
        (Clip::Ion, 0.4, 1.12)
    } else if weapon.starts_with("protoncannon") {
        (Clip::Cannon, 0.40, 1.15)
    } else if weapon.contains("cannon") {
        (Clip::Heavy, 0.38, 1.01)
    } else if shot.turret && chassis.contains("yt1300") {
        (Clip::Quad, 0.36, 1.)
    } else if shot.turret && chassis == "firstordertierbheavy" {
        (Clip::Heavy, 0.38, 0.93)
    } else if shot.turret {
        (Clip::Turret, 0.39, if green { 0.91 } else { 1. })
    } else if chassis == "firesprayclasspatrolcraft" {
        (Clip::Slave, 0.38, 1.)
    } else if chassis == "omicronclassattackshuttle" {
        (Clip::Laser, 0.38, 0.88)
    } else if chassis == "sheathipedeiclassshuttle" {
        (Clip::DroidGun, 0.36, 0.97)
    } else if chassis == "resistanceracer" {
        (Clip::Laser, 0.36, 1.21)
    } else if chassis.contains("droid") {
        (
            Clip::DroidGun,
            0.37,
            if chassis.starts_with("vulture") {
                1.15
            } else {
                1.
            },
        )
    } else if green {
        (
            Clip::Green,
            0.38,
            if chassis.contains("interceptor") {
                1.16
            } else {
                1.02
            },
        )
    } else {
        (
            Clip::Laser,
            0.38,
            if chassis.ends_with("ywing") {
                0.89
            } else {
                1.06
            },
        )
    };
    const MODULATION: [(f32, f32); 5] = [
        (1., 1.),
        (1.04, 0.89),
        (0.96, 0.91),
        (1.018, 0.86),
        (0.985, 0.95),
    ];
    let (pitch, gain) = MODULATION[index % MODULATION.len()];
    Cue::new(clip, level * gain, speed * pitch)
}

pub fn attack(out: &mut Vec<Cue>, state: &GameState, shot: &Shot, range: Option<f32>) {
    let position = |id| {
        state
            .ship(id)
            .map(|s| s.pose)
            .or_else(|| state.devices.remote(id).map(|d| d.pose))
    };
    let distance = position(shot.attacker)
        .zip(position(shot.defender))
        .map_or(160., |(a, b)| {
            ((a.x - b.x) as f32).hypot((a.y - b.y) as f32) / 1000.
        });
    let attacker = state
        .squad_ship(shot.attacker)
        .and_then(|s| s.card.as_ref());
    let chassis = attacker.map_or("", |card| card.ship.xws.as_str());
    let (ordnance, travel, times) = table::shot_audio(shot, chassis, range.unwrap_or(distance));
    let Some(&first) = times.first() else { return };
    if ordnance {
        let rate = if shot.weapon.starts_with("ion") {
            1.24
        } else if shot.weapon.starts_with("advproton") {
            0.80
        } else {
            1.
        };
        let (clip, level) = if shot.weapon.contains("protontorpedoes") {
            (Clip::Proton, 0.58)
        } else {
            (Clip::Launch, 0.64)
        };
        out.push(Cue::new(clip, level, rate).after(first));
    } else if shot.weapon.contains("beam") {
        out.push(Cue::new(Clip::Barrier, 0.56, 1.28).after(first));
    } else {
        let green =
            attacker.is_some_and(|c| matches!(c.faction.as_str(), "galacticempire" | "firstorder"));
        for (index, time) in times.iter().copied().enumerate() {
            out.push(gunshot(shot, chassis, green, index).after(time));
        }
    }
    if !shot.hit {
        return;
    }
    let delay = first + travel;
    let rate = if ordnance { 0.89 } else { 1. };
    let shield = match shot.shield {
        Impact::Crit => Some(Cue::new(Clip::ShieldCrit, 0.63, rate)),
        Impact::Hit => Some(Cue::new(Clip::ShieldHit, 0.50, rate)),
        Impact::None => None,
    };
    if let Some(cue) = shield {
        out.push(cue.after(delay));
    }
    // Krytyk w kadłub zamyka serię. Pojedyncza torpeda po przejściu
    // przez pole potrzebuje jeszcze chwili na dotarcie do poszycia.
    let first_hull = if shot.shield.present() {
        times.get(1).copied().unwrap_or(first + Shot::PENETRATION)
    } else {
        first
    };
    match shot.hull {
        Impact::Crit => {
            let last = times.last().copied().unwrap_or(first).max(first_hull);
            out.push(Cue::new(Clip::HullCrit, 0.58, rate).after(last + travel));
        }
        Impact::Hit => out.push(Cue::new(Clip::HullHit, 0.48, rate).after(first_hull + travel)),
        Impact::None if !shot.shield.present() => {
            out.push(Cue::new(Clip::Kick, 0.37, 1.32).after(delay))
        }
        Impact::None => {}
    }
}

#[derive(Resource, Default)]
pub struct Mixer {
    samples: Vec<Handle<AudioSource>>,
    pending: Vec<Cue>,
    game: Option<icewing_core::state::GameId>,
    pub preview: Option<SoundGroup>,
}

fn mixed(name: &str) -> Option<AudioSource> {
    let &(_, bytes) = MIX.iter().find(|(key, _)| *key == name)?;
    local::checked(bytes.to_vec())
}

fn load(net: Res<NetSettings>, mut sources: ResMut<Assets<AudioSource>>, mut mixer: ResMut<Mixer>) {
    mixer.samples = BANK
        .iter()
        .zip(NAMES)
        .zip(ORIGINALS)
        .map(|((&stock, &name), &original)| {
            // Lokalna podmiana pojedynczego efektu lub całej rodziny ma
            // pierwszeństwo przed miksem wybranym przy budowaniu programu.
            let user = local::clip(&net.profile.dir, name).or_else(|| {
                if name == original {
                    None
                } else {
                    local::clip(&net.profile.dir, original)
                }
            });
            let source = user
                .or_else(|| {
                    mixed(name).or_else(|| {
                        if original == name {
                            None
                        } else {
                            mixed(original)
                        }
                    })
                })
                .unwrap_or_else(|| AudioSource {
                    bytes: stock.into(),
                });
            sources.add(source)
        })
        .collect();
}

// Egui zna rzeczywiście kliknięty element, łącznie z własnymi przyciskami.
// Pusty obszar stołu, obrót kamery i samo najechanie pozostają ciche.
fn interface(
    mut contexts: EguiContexts,
    selected: Res<Selection>,
    mut last: Local<Option<Entity>>,
    mut game: ResMut<Game>,
    mut mixer: ResMut<Mixer>,
    mut alarm: Local<MatchAlarm>,
) {
    let session = game.session.as_ref().filter(|_| !game.joining());
    if alarm.update(
        session.map(|s| s.state().game_id),
        session.is_some_and(|s| {
            !s.state().mission.scenario.is_campaign() && s.match_time_left().is_zero()
        }),
    ) {
        game.sounds.extend(time_up());
    }
    let picked = selected.0 != *last && selected.0.is_some();
    *last = selected.0;
    // Testujemy sam wybrany kanał, bez dodatkowego kliknięcia interfejsu.
    if let Some(group) = mixer.preview.take() {
        game.sounds.push(Cue::preview(group));
    } else if picked {
        game.sounds.push(Cue::new(Clip::Select, 0.32, 1.14));
    } else if let Ok(ctx) = contexts.ctx_mut()
        && ctx.interaction_snapshot(|i| i.clicked.is_some())
    {
        game.sounds.push(Cue::new(Clip::Click, 0.52, 1.));
    }
}

// Bevy nie tworzy AudioSink bez urządzenia wyjściowego. Usuwamy wtedy
// także nigdy nierozpoczęte odtworzenia.
#[derive(Component)]
struct Voice {
    age: f32,
    cue: Cue,
}

fn playback(
    mut commands: Commands,
    mut game: ResMut<Game>,
    settings: Res<AppSettings>,
    clock: Res<UiClock>,
    time: Res<Time>,
    mut mixer: ResMut<Mixer>,
    mut voices: Query<(Entity, &mut Voice, Option<&mut AudioSink>)>,
) {
    let id = game.state().map(|st| st.game_id);
    let reset = mixer.game != id || clock.frozen;
    mixer.game = id;
    if reset {
        mixer.pending.clear();
    }
    let new_preview = game.sounds.iter().any(|cue| cue.role == CueRole::Preview);
    let mut count = 0;
    for (entity, mut voice, sink) in &mut voices {
        voice.age += time.delta_secs();
        let gain = voice.cue.volume(&settings);
        if reset
            || gain == 0.
            || (new_preview && voice.cue.role == CueRole::Preview)
            || (sink.is_none() && voice.age > 0.5)
        {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(mut sink) = sink {
            if sink.is_added() {
                debug!("Audio sink ready");
            }
            if sink.is_added() || settings.is_changed() {
                sink.set_volume(Volume::Linear(gain));
            }
        }
        count += 1;
    }
    if clock.frozen {
        game.sounds.clear();
        return;
    }
    let mixer = &mut *mixer;
    for cue in &mut mixer.pending {
        cue.delay -= time.delta_secs();
    }
    for cue in game.sounds.drain(..) {
        // Alarm ma najwyżej trzy tony na partię. Pełna kolejka wystrzałów
        // ani równoczesne potwierdzenie w interfejsie nie mogą go wyciszyć.
        let duplicate = mixer.pending.iter().any(|c| {
            c.group == cue.group && c.clip == cue.clip && (c.delay - cue.delay).abs() < 0.035
        });
        if cue.role == CueRole::TimeUp || (mixer.pending.len() < 24 && !duplicate) {
            mixer.pending.push(cue);
        }
    }
    mixer.pending.retain(|cue| {
        let gain = cue.volume(&settings);
        if gain == 0. {
            return false;
        }
        if cue.delay > 0. {
            return true;
        }
        if count < 10 || cue.role == CueRole::TimeUp {
            debug!(
                "Playing {:?} at {:.2}x, gain {:.2}",
                cue.clip, cue.speed, gain
            );
            commands.spawn((
                AudioPlayer::new(mixer.samples[cue.clip as usize].clone()),
                PlaybackSettings::DESPAWN
                    .with_volume(Volume::Linear(gain))
                    .with_speed(cue.speed),
                Voice { age: 0., cue: *cue },
            ));
            count += 1;
        }
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Decodable;
    use icewing_core::geometry::Direction;

    #[test]
    fn chat_obeys_interface_mute_and_is_a_single_two_part_signal() {
        let settings = AppSettings {
            ui_volume: 0,
            ..default()
        };
        let signal = chat_notification();
        assert_eq!(signal[0].delay, 0.);
        assert!(signal[1].delay > 0.);
        for cue in signal {
            assert_eq!(cue.group, SoundGroup::Interface);
            assert!(cue.volume(&AppSettings::default()) > 0.);
            assert_eq!(cue.volume(&settings), 0.);
        }
    }

    #[test]
    fn master_scales_every_group_and_zero_mutes_all() {
        let mut settings = AppSettings {
            ui_volume: 10,
            table_volume: 30,
            bomb_volume: Some(70),
            dice_volume: Some(40),
            token_volume: Some(50),
            ..default()
        };
        for (clip, expected) in [
            (Clip::Click, 0.1),
            (Clip::Laser, 0.3),
            (Clip::Bomb, 0.7),
            (Clip::Die, 0.4),
            (Clip::Pair, 0.4),
            (Clip::Dice, 0.4),
            (Clip::DieTap, 0.4),
            (Clip::Lock, 0.5),
            (Clip::TokenPlace, 0.5),
            (Clip::TokenLift, 0.5),
        ] {
            let cue = Cue::new(clip, 0.5, 1.);
            for master in [0, 50, 100, 255] {
                settings.master_volume = master;
                let gain = 0.5 * expected * (f32::from(master.min(100)) / 100.);
                assert_eq!(cue.volume(&settings), gain);
            }
        }
    }

    #[test]
    fn dice_and_tokens_preview_and_mute_independently() {
        use icewing_core::{PlayerId, state::DieFace};
        let settings = AppSettings {
            dice_volume: Some(0),
            token_volume: Some(45),
            ..default()
        };
        assert_eq!(Cue::preview(SoundGroup::Dice).volume(&settings), 0.);
        assert!(Cue::preview(SoundGroup::Tokens).volume(&settings) > 0.);
        for (size, expected) in [
            (1, Clip::Die),
            (2, Clip::Pair),
            (3, Clip::Dice),
            (6, Clip::Dice),
        ] {
            let cue = dice(size, 0.17);
            assert_eq!(cue.clip, expected);
            assert_eq!(cue.delay, 0.17);
            assert_eq!(cue.volume(&settings), 0.);
        }
        assert_eq!(die_tap(0., 0.6).volume(&settings), 0.);
        let first = Event::FirstPlayerRolled {
            owner: PlayerId::Host,
            roll: 1,
            winner: PlayerId::Host,
            host: vec![DieFace::Hit; 3],
            guest: vec![DieFace::Blank; 3],
        };
        assert_eq!(
            event(&first, &GameState::new(default())).unwrap().clip,
            Clip::Dice
        );
        let settings = AppSettings {
            dice_volume: Some(55),
            token_volume: Some(0),
            ..settings
        };
        assert!(Cue::preview(SoundGroup::Dice).volume(&settings) > 0.);
        assert_eq!(Cue::preview(SoundGroup::Tokens).volume(&settings), 0.);
    }

    #[test]
    fn token_changes_make_one_sound_per_entry_and_canceled_locks_do_not_ping() {
        let put = |ship, token| Event::TokenAdded {
            ship,
            token,
            count: 1,
        };
        let take = |ship, token| Event::TokenRemoved {
            ship,
            token,
            count: 0,
        };
        let focus = Token::Focus;
        let lock = Token::Lock { target: 3 };
        let clip = |events: &[Event]| tokens(events).map(|cue| cue.clip);
        let spent = Event::TokenSpent {
            ship: 1,
            token: focus,
        };
        assert_eq!(clip(std::slice::from_ref(&spent)), None);
        assert_eq!(clip(&[take(1, focus), spent]), Some(Clip::TokenLift));
        assert_eq!(
            clip(&[take(1, focus), put(2, focus)]),
            Some(Clip::TokenPlace)
        );
        assert_eq!(clip(&[take(1, focus), put(2, lock)]), Some(Clip::Lock));
        assert_eq!(
            clip(&[put(1, lock), take(1, lock), take(1, Token::Jam)]),
            Some(Clip::TokenLift)
        );
        assert_eq!(
            clip(&[Event::TokensCleared {
                ship: 1,
                tokens: vec![(focus, 2)]
            }]),
            Some(Clip::TokenLift)
        );
        assert_eq!(
            clip(&[Event::TokensCleared {
                ship: 1,
                tokens: vec![]
            }]),
            None
        );
        let counter = |counter| Event::CounterChanged {
            ship: 1,
            counter,
            from: 2,
            to: 1,
        };
        assert_eq!(clip(&[counter(Counter::Force)]), Some(Clip::TokenLift));
        assert_eq!(
            clip(&[counter(Counter::Shields), counter(Counter::Hull)]),
            None
        );
    }

    #[test]
    fn lifting_one_of_several_tokens_or_fuses_plays_a_lift() {
        let clip = |event| tokens(&[event]).map(|cue| cue.clip);
        for (added, expected) in [(true, Clip::TokenPlace), (false, Clip::TokenLift)] {
            assert_eq!(
                clip(Event::CardTokensChanged {
                    ship: 1,
                    card: icewing_core::signal::CardSlot::Pilot,
                    tokens: vec![(Token::Focus, 1)],
                    added,
                }),
                Some(expected)
            );
            assert_eq!(
                clip(Event::FuseChanged {
                    device: 1,
                    from: if added { 0 } else { 2 },
                    fuses: 1,
                }),
                Some(expected)
            );
        }
    }

    #[test]
    fn bombs_and_mines_control_placement_and_explosions_but_not_other_launches() {
        use icewing_core::{PlayerId, rules::devices::Device};
        let st = GameState::new(default());
        let muted = AppSettings {
            bomb_volume: Some(0),
            ..default()
        };
        let solo = AppSettings {
            table_volume: 0,
            bomb_volume: Some(65),
            ..default()
        };
        let make_device = |kind| Device {
            id: 2,
            ship: 1,
            owner: PlayerId::Host,
            kind,
            pose: default(),
            fuses: 0,
            damage: 0,
            charges: 0,
            engaged: false,
        };
        for (kind, clip) in [
            (DeviceKind::ProtonBomb, Clip::Bomb),
            (DeviceKind::ConcussionBomb, Clip::Bomb),
            (DeviceKind::BlazerBomb, Clip::Bomb),
            (DeviceKind::Bomblet, Clip::Bomb),
            (DeviceKind::ThermalDetonator, Clip::Bomb),
            (DeviceKind::IonBomb, Clip::Ionize),
            (DeviceKind::ElectroProtonBomb, Clip::Ionize),
            (DeviceKind::ConnerNet, Clip::Ionize),
            (DeviceKind::SeismicCharge, Clip::Seismic),
            (DeviceKind::ProximityMine, Clip::Mine),
            (DeviceKind::ClusterMine, Clip::Mine),
            (DeviceKind::ClusterMineSide, Clip::Mine),
        ] {
            let device = make_device(kind);
            for (e, expected) in [
                (
                    Event::DevicePlaced {
                        ship: 1,
                        device,
                        launch: false,
                    },
                    Clip::Release,
                ),
                (
                    Event::DevicePlaced {
                        ship: 1,
                        device,
                        launch: true,
                    },
                    Clip::Launch,
                ),
                (Event::DeviceDetonated { device }, clip),
            ] {
                let cue = event(&e, &st).unwrap();
                assert_eq!(cue.clip, expected);
                assert_eq!(cue.volume(&muted), 0.);
                assert!(cue.volume(&solo) > 0.);
            }
        }
        let blaze = Event::DevicePlaced {
            ship: 1,
            device: make_device(DeviceKind::Blaze),
            launch: false,
        };
        assert!(event(&blaze, &st).is_none());
        for launch in [true, false] {
            let probe = Event::DevicePlaced {
                ship: 1,
                device: make_device(DeviceKind::Drk1),
                launch,
            };
            let cue = event(&probe, &st).unwrap();
            assert!(cue.volume(&muted) > 0.);
            assert_eq!(cue.volume(&solo), 0.);
        }
    }

    #[test]
    fn chassis_keep_their_voice_during_special_moves_without_clipping() {
        let cases = [
            ("t65xwing", Clip::Plasma),
            ("t70xwing", Clip::Plasma),
            ("rz1awing", Clip::Racer),
            ("rz2awing", Clip::Racer),
            ("firstordertierbheavy", Clip::BruteFO),
            ("omicronclassattackshuttle", Clip::Marauder),
            ("sheathipedeiclassshuttle", Clip::Courier),
            ("resistanceracer", Clip::Ace),
            ("tiefofighter", Clip::Whine),
            ("tieininterceptor", Clip::Interceptor),
            ("hyenaclassdroidbomber", Clip::Droid),
            ("vultureclassdroidfighter", Clip::Droid),
            ("btla4ywing", Clip::Pulse),
            ("modifiedyt1300lightfreighter", Clip::FalconA),
            ("laatigunship", Clip::Rotor),
            ("z95af4headhunter", Clip::Fly),
        ];
        let mut voices = Vec::new();
        for (xws, expected) in cases {
            let ship = Ship {
                name: xws.into(),
                ship: Some(xws.into()),
                base_mm: 40.,
                pilot: None,
                game: Some(1),
            };
            let voice = engine(xws, ship.base_mm);
            assert!(!voices.contains(&voice), "{xws}");
            voices.push(voice);
            for mode in [
                Flight::Cruise,
                Flight::Boost,
                Flight::Roll(Direction::Left),
                Flight::Flip,
                Flight::Slam,
                Flight::Decloak,
            ] {
                let request = AnimRequest {
                    flight: mode,
                    contacts: vec![],
                    ship: 1,
                    seconds: 1.,
                    samples: vec![],
                    undo: false,
                };
                let cues: Vec<_> = flight(&ship, &request, 0).collect();
                assert_eq!(cues.len(), if mode == Flight::Cruise { 1 } else { 2 });
                assert_eq!(cues[0].clip, expected);
                assert_eq!(cues[0].speed, voice.1);
                assert!(cues[1..].iter().all(|c| c.clip != expected));
                // Nawet równoczesne maksima obu próbek przy głośności 100%.
                assert!(cues.iter().map(|c| c.level).sum::<f32>() < 0.9);
            }
        }
    }

    #[test]
    fn optional_bank_contains_only_playable_named_clips() {
        for &(name, bytes) in MIX {
            assert!(NAMES.contains(&name), "{name}");
            let source =
                local::checked(bytes.to_vec()).unwrap_or_else(|| panic!("cannot decode {name}"));
            let peak = source.decoder().map(f32::abs).fold(0., f32::max);
            assert!((0.08..0.92).contains(&peak), "{name} peak {peak}");
        }
    }

    #[test]
    fn each_family_cycles_its_own_flybys() {
        for (ship, count) in [
            ("t65xwing", 3),
            ("tielnfighter", 3),
            ("btla4ywing", 2),
            ("modifiedyt1300lightfreighter", 3),
            ("firesprayclasspatrolcraft", 2),
        ] {
            let (motor, _) = engine(ship, 40.);
            let mut used = vec![];
            for i in 0..count {
                let clip = take(motor, i);
                assert!(!used.contains(&clip));
                used.push(clip);
            }
            assert_eq!(take(motor, count), motor);
        }
    }

    #[test]
    fn embedded_bank_decodes_and_has_no_silent_or_clipped_effects() {
        for (i, &bytes) in BANK.iter().enumerate() {
            assert!(!BANK[..i].contains(&bytes), "duplicate clip {}", NAMES[i]);
            let sound = AudioSource {
                bytes: bytes.into(),
            };
            let peak = sound.decoder().map(f32::abs).fold(0., f32::max);
            assert!((0.08..0.99).contains(&peak), "{peak}");
        }
    }

    #[test]
    fn gunfire_follows_muzzle_times_and_has_one_shield_impact() {
        let state = GameState::new(Default::default());
        for (weapon, expected) in [
            ("", Clip::Laser),
            ("heavylasercannon", Clip::Heavy),
            ("ioncannonturret", Clip::IonGun),
            ("dorsalturret", Clip::Turret),
            ("protoncannons", Clip::Cannon),
        ] {
            let shot = Shot {
                attacker: 1,
                defender: 2,
                hit: true,
                shield: Impact::Hit,
                hull: Impact::None,
                turret: weapon.ends_with("turret"),
                weapon: weapon.into(),
            };
            let mut out = vec![];
            attack(&mut out, &state, &shot, None);
            let (_, travel, times) = table::shot_audio(&shot, "", 160.);
            let impact = out.pop().unwrap();
            assert_eq!(impact.clip, Clip::ShieldHit);
            assert_eq!(impact.delay, times[0] + travel);
            assert_eq!(out.len(), times.len());
            assert!(out.windows(2).all(|pair| pair[0].speed != pair[1].speed));
            for (cue, time) in out.iter().zip(times) {
                assert_eq!(cue.clip, expected);
                assert_eq!(cue.delay, time);
            }
        }
    }

    #[test]
    fn shield_and_hull_report_distinct_impacts_at_contact() {
        let st = GameState::new(Default::default());
        let mut shot = Shot {
            attacker: 1,
            defender: 2,
            turret: false,
            hit: true,
            shield: Impact::Crit,
            hull: Impact::Crit,
            weapon: String::new(),
        };
        assert_eq!(gunshot(&shot, "", true, 0).clip, Clip::Green);
        assert_eq!(
            gunshot(&shot, "firesprayclasspatrolcraft", false, 0).clip,
            Clip::Slave
        );
        assert_eq!(
            gunshot(&shot, "hyenaclassdroidbomber", false, 0).clip,
            Clip::DroidGun
        );
        shot.turret = true;
        assert_eq!(
            gunshot(&shot, "modifiedyt1300lightfreighter", false, 0).clip,
            Clip::Quad
        );
        shot.turret = false;
        let mut out = vec![];
        attack(&mut out, &st, &shot, None);
        let (_, travel, times) = table::shot_audio(&shot, "", 160.);
        let hull = out.pop().unwrap();
        let shield = out.pop().unwrap();
        assert_eq!(shield.clip, Clip::ShieldCrit);
        assert_eq!(shield.delay, times[0] + travel);
        assert_eq!(hull.clip, Clip::HullCrit);
        assert_eq!(hull.delay, times.last().unwrap() + travel);
        assert!(hull.delay > shield.delay);
        shot.hull = Impact::Hit;
        shot.shield = Impact::None;
        out.clear();
        attack(&mut out, &st, &shot, None);
        let hit = out.pop().unwrap();
        assert_eq!(hit.clip, Clip::HullHit);
        assert_eq!(hit.delay, times[0] + travel);
    }

    #[test]
    fn misses_have_no_impact_and_groups_mute_independently() {
        let mut shot = Shot {
            turret: false,
            attacker: 1,
            defender: 2,
            hit: false,
            shield: Impact::Hit,
            hull: Impact::Crit,
            weapon: "protontorpedoes".into(),
        };
        let st = GameState::new(Default::default());
        let mut out = vec![];
        for (weapon, expected) in [
            ("tractorbeam", Clip::Barrier),
            ("clustermissiles", Clip::Launch),
            ("ionmissiles", Clip::Launch),
            ("protontorpedoes", Clip::Proton),
        ] {
            let miss = Shot {
                weapon: weapon.into(),
                ..shot.clone()
            };
            out.clear();
            attack(&mut out, &st, &miss, None);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].clip, expected);
        }
        shot.hit = true;
        out.clear();
        attack(&mut out, &st, &shot, None);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].clip, Clip::ShieldHit);
        assert!(out[1].delay > 0. && out[2].delay > out[1].delay);
        let settings = AppSettings {
            ui_volume: 0,
            ..default()
        };
        assert_eq!(Cue::denied().volume(&settings), 0.);
        assert!(out[0].volume(&settings) > 0.);
    }

    #[test]
    fn time_up_reaches_audio_players_even_during_a_full_volley() {
        let mut app = App::new();
        app.init_resource::<Game>()
            .init_resource::<AppSettings>()
            .init_resource::<UiClock>()
            .init_resource::<Time>()
            .insert_resource(Mixer {
                samples: vec![Handle::default(); BANK.len()],
                pending: vec![Cue::new(Clip::Laser, 0.3, 1.).after(2.); 24],
                ..default()
            })
            .add_systems(Last, playback);
        for _ in 0..10 {
            app.world_mut().spawn(Voice {
                age: 0.,
                cue: Cue::new(Clip::Laser, 0.3, 1.),
            });
        }
        app.world_mut()
            .resource_mut::<Game>()
            .sounds
            .extend(time_up());
        let mut started = Vec::new();
        for ms in [0, 250, 30, 250, 30, 200] {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(ms));
            app.update();
            let world = app.world_mut();
            for (voice, settings, _) in world
                .query::<(&Voice, &PlaybackSettings, &AudioPlayer)>()
                .iter(world)
            {
                if voice.age == 0. {
                    assert_eq!(voice.cue.role, CueRole::TimeUp);
                    started.push(settings.speed);
                }
            }
        }
        assert_eq!(started, [1.24, 1.24, 0.78]);
    }

    #[test]
    fn time_up_sounds_once_per_game_without_replaying_on_resume_or_resync() {
        let a = Some(icewing_core::GameId([1; 16]));
        let b = Some(icewing_core::GameId([2; 16]));
        let mut alarm = MatchAlarm::default();
        assert!(!alarm.update(a, false));
        assert!(!alarm.update(a, false));
        assert!(alarm.update(a, true));
        assert!(!alarm.update(a, true));
        assert!(!alarm.update(a, false));
        assert!(!alarm.update(a, true));
        assert!(!alarm.update(None, false));
        assert!(!alarm.update(a, true));
        assert!(!alarm.update(b, false));
        assert!(alarm.update(b, true));
        let muted = AppSettings {
            ui_volume: 0,
            ..default()
        };
        let signal = time_up();
        assert!(signal.windows(2).all(|s| s[0].delay < s[1].delay));
        for cue in signal {
            assert_eq!(cue.group, SoundGroup::Interface);
            assert_eq!(cue.volume(&muted), 0.);
            assert!(cue.volume(&AppSettings::default()) > 0.);
        }
    }
}
