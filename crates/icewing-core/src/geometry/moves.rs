//! Manewry i ruchy z akcji, ich trajektorie z LUT i modyfikatory jak w `MoveData.lua` modu.

use super::pose::{Offset, Pose, apply};
use super::shape::{Shape, template_world};
use super::{Lut, viper_lut};

/// Część ruchu odpowiadająca pełnemu ruchowi (`MoveData.partMax` w modzie).
pub const PART_MAX: u16 = 1000;

/// Rozmiar bazy statku (baza ogromna nie jest obsługiwana: brak jej w LUT).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum BaseSize {
    Small,
    Medium,
    Large,
}

impl BaseSize {
    pub const ALL: [BaseSize; 3] = [BaseSize::Small, BaseSize::Medium, BaseSize::Large];

    /// Bok bazy w mm.
    pub const fn mm(self) -> f64 {
        match self {
            BaseSize::Small => 40.0,
            BaseSize::Medium => 60.0,
            BaseSize::Large => 80.0,
        }
    }

    /// Nazwa bazy w LUT modu.
    pub const fn lut_name(self) -> &'static str {
        match self {
            BaseSize::Small => "smallBase",
            BaseSize::Medium => "mediumBase",
            BaseSize::Large => "largeBase",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Direction {
    Left,
    Right,
}

impl Direction {
    pub const fn opposite(self) -> Self {
        match self {
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
        }
    }
}

/// Rodzaj szablonu manewru.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Bearing {
    Straight,
    Bank,
    Turn,
}

/// Odmiana manewru (sufiks kodu modu).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum ManeuverExtra {
    None,
    /// `k`: prosta i obrót o 180 stopni (tylko przy pełnym ruchu).
    Koiogran,
    /// `s`: pętla Segnora, łuk i obrót o 180 stopni (tylko przy pełnym ruchu).
    Segnor,
    /// `t`: beczka Talona. Na łuku: +90 stopni do środka skrętu przy pełnym ruchu.
    /// Na skręcie: osobna trajektoria `talon` z LUT.
    Talon,
    /// `ft`: beczka Talona na skręcie z przesunięciem 10 mm do przodu (`talonF`).
    TalonForward,
    /// `bt`: beczka Talona na skręcie z przesunięciem 10 mm do tyłu (`talonB`).
    TalonBackward,
    /// `r`: manewr wsteczny.
    Reverse,
    /// `z`: ślizg boczny (`bankSlip`/`turnSlip`).
    Sideslip,
}

/// Manewr z tarczy.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Maneuver {
    pub bearing: Bearing,
    pub speed: u8,
    /// `None` dla prostej, `Some` dla łuku i skrętu.
    pub direction: Option<Direction>,
    pub extra: ManeuverExtra,
}

impl Maneuver {
    pub const fn straight(speed: u8) -> Self {
        Self {
            bearing: Bearing::Straight,
            speed,
            direction: None,
            extra: ManeuverExtra::None,
        }
    }

    pub const fn bank(direction: Direction, speed: u8) -> Self {
        Self {
            bearing: Bearing::Bank,
            speed,
            direction: Some(direction),
            extra: ManeuverExtra::None,
        }
    }

    pub const fn turn(direction: Direction, speed: u8) -> Self {
        Self {
            bearing: Bearing::Turn,
            speed,
            direction: Some(direction),
            extra: ManeuverExtra::None,
        }
    }

    pub const fn with_extra(self, extra: ManeuverExtra) -> Self {
        Self { extra, ..self }
    }

    /// Trzy końce szablonu ma Tallon na skręcie, nie wariant na łuku.
    pub fn tallon_offset(self) -> Option<RollOffset> {
        match (self.bearing, self.extra) {
            (Bearing::Turn, ManeuverExtra::TalonForward) => Some(RollOffset::Forward),
            (Bearing::Turn, ManeuverExtra::Talon) => Some(RollOffset::Center),
            (Bearing::Turn, ManeuverExtra::TalonBackward) => Some(RollOffset::Backward),
            _ => None,
        }
    }

    /// Wyrównanie wybiera się przy wykonaniu. Na tarczy jest tylko jeden Tallon.
    pub fn with_tallon_offset(self, offset: RollOffset) -> Self {
        if self.tallon_offset().is_none() {
            return self;
        }
        self.with_extra(match offset {
            RollOffset::Forward => ManeuverExtra::TalonForward,
            RollOffset::Center => ManeuverExtra::Talon,
            RollOffset::Backward => ManeuverExtra::TalonBackward,
        })
    }

    pub fn on_dial(self) -> Self {
        self.with_tallon_offset(RollOffset::Center)
    }

    /// Ten sam manewr w drugą stronę.
    pub const fn mirrored(self) -> Self {
        let direction = match self.direction {
            Some(d) => Some(d.opposite()),
            None => None,
        };
        Self { direction, ..self }
    }
}

/// Przesunięcie końca szablonu przy beczce i podobnych ruchach (cyfra 1/2/3 w kodzie modu).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum RollOffset {
    Forward,
    Center,
    Backward,
}

impl RollOffset {
    /// Indeks wpisu w LUT (1 = do przodu, 2 = środek, 3 = do tyłu).
    pub const fn index(self) -> u8 {
        match self {
            RollOffset::Forward => 1,
            RollOffset::Center => 2,
            RollOffset::Backward => 3,
        }
    }
}

/// Czy łuk/skręt przy beczce bokiem prowadzi do przodu (`f`) czy do tyłu (`b`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Slant {
    Forward,
    Backward,
}

/// Ruch wykonywany akcją albo zdolnością (tylko pełny, bez ruchu częściowego).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum ActionMove {
    /// `r[123]?[rle][123]?`: beczka szablonem prostej `length` (2 i 3 tylko mała baza;
    /// dla większych baz mod używa zwykłej beczki).
    BarrelRoll {
        direction: Direction,
        length: u8,
        offset: RollOffset,
    },
    /// `s[1-5]b`, `b[rle][123]b`, `t[rle][123]b`.
    Boost {
        bearing: Bearing,
        direction: Option<Direction>,
        speed: u8,
    },
    /// `a1` (do przodu) i `a2` (do tyłu).
    Adjust { forward: bool },
    /// `c[rle][123]`: odsłonięcie bokiem (szablon prostej 2).
    Decloak {
        direction: Direction,
        offset: RollOffset,
    },
    /// `cs`: odsłonięcie do przodu (prosta 2 dla małej bazy, prosta 1 dla większych).
    DecloakForward,
    /// `v[123]?[rle][fb][123]?`: beczka szablonem łuku `length` (StarViper), tylko mała baza.
    ViperRoll {
        direction: Direction,
        slant: Slant,
        length: u8,
        offset: RollOffset,
    },
    /// `vt[rle][fb][123]`: beczka szablonem skrętu 1, tylko mała baza.
    ViperTurnRoll {
        direction: Direction,
        slant: Slant,
        offset: RollOffset,
    },
    /// `e[rle][fb][123]`: odsłonięcie Echo bokiem (łuk 2), tylko mała baza.
    EchoDecloak {
        direction: Direction,
        slant: Slant,
        offset: RollOffset,
    },
    /// `es[rle]`: odsłonięcie Echo do przodu (łuk 2).
    EchoDecloakForward { direction: Direction },
}

impl ActionMove {
    /// Ten sam ruch w drugą stronę.
    pub const fn mirrored(self) -> Self {
        use ActionMove as A;
        match self {
            A::BarrelRoll {
                direction,
                length,
                offset,
            } => A::BarrelRoll {
                direction: direction.opposite(),
                length,
                offset,
            },
            A::Boost {
                bearing,
                direction,
                speed,
            } => A::Boost {
                bearing,
                direction: match direction {
                    Some(d) => Some(d.opposite()),
                    None => None,
                },
                speed,
            },
            A::Adjust { forward } => A::Adjust { forward },
            A::Decloak { direction, offset } => A::Decloak {
                direction: direction.opposite(),
                offset,
            },
            A::DecloakForward => A::DecloakForward,
            A::ViperRoll {
                direction,
                slant,
                length,
                offset,
            } => A::ViperRoll {
                direction: direction.opposite(),
                slant,
                length,
                offset,
            },
            A::ViperTurnRoll {
                direction,
                slant,
                offset,
            } => A::ViperTurnRoll {
                direction: direction.opposite(),
                slant,
                offset,
            },
            A::EchoDecloak {
                direction,
                slant,
                offset,
            } => A::EchoDecloak {
                direction: direction.opposite(),
                slant,
                offset,
            },
            A::EchoDecloakForward { direction } => A::EchoDecloakForward {
                direction: direction.opposite(),
            },
        }
    }
}

/// Dowolny ruch statku: manewr z tarczy albo ruch z akcji.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Move {
    Maneuver(Maneuver),
    Action(ActionMove),
}

impl Move {
    pub const fn mirrored(self) -> Self {
        match self {
            Move::Maneuver(m) => Move::Maneuver(m.mirrored()),
            Move::Action(a) => Move::Action(a.mirrored()),
        }
    }
}

impl From<Maneuver> for Move {
    fn from(m: Maneuver) -> Self {
        Move::Maneuver(m)
    }
}

impl From<ActionMove> for Move {
    fn from(a: ActionMove) -> Self {
        Move::Action(a)
    }
}

/// Ruch niewykonalny dla podanych parametrów.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MoveError {
    /// Prędkość albo długość szablonu poza zakresem.
    InvalidSpeed,
    /// Niedozwolone połączenie pól (np. prosta z kierunkiem, Segnor na prostej).
    InvalidCombination,
    /// Ruchu nie ma dla tej bazy (np. beczka StarVipera dla dużej bazy).
    NotForBase,
}

// ---------------------------------------------------------------------------------------------
// Specyfikacja ruchu: odpowiednik `MoveData.DecodeInfo` po rozstrzygnięciu kodu.

/// Modyfikator stosowany tylko przy pełnym ruchu (`MoveData.ApplyFinalModifiers`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FinalRot {
    None,
    /// +180 stopni (koiogran, Segnor).
    TurnAround,
    /// +90 stopni w stronę przesunięcia (beczka Talona na łuku).
    TurnInward,
}

/// Miejsce przyłożenia szablonu do bazy (`MoveModule.GetTemplateOrigin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateAt {
    Front,
    Back,
    Left,
    Right,
}

impl TemplateAt {
    const fn side(d: Direction) -> Self {
        match d {
            Direction::Left => TemplateAt::Left,
            Direction::Right => TemplateAt::Right,
        }
    }
}

/// Kształt szablonu w jego własnym układzie (wzdłuż kierunku przyłożenia).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TemplateGeom {
    /// Prostokąt: `width` w poprzek, `length` wzdłuż kierunku przyłożenia.
    Box { width: f64, length: f64 },
    /// Pas szerokości 20 mm wzdłuż łuku o promieniu środkowym `radius`.
    Arc {
        radius: f64,
        angle_deg: f64,
        curve: Direction,
        segments: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TemplateSpec {
    pub at: TemplateAt,
    pub geom: TemplateGeom,
}

/// Promienie środkowe szablonów (`Dim.XWingTemplates`).
const BANK_RADIUS: [f64; 3] = [80.0, 130.0, 180.0];
const TURN_RADIUS: [f64; 3] = [35.0, 62.5, 90.0];

fn straight_template(at: TemplateAt, speed: u8) -> TemplateSpec {
    TemplateSpec {
        at,
        geom: TemplateGeom::Box {
            width: 20.0,
            length: 40.0 * f64::from(speed),
        },
    }
}

fn arc_template(at: TemplateAt, bearing: Bearing, speed: u8, curve: Direction) -> TemplateSpec {
    let i = usize::from(speed.clamp(1, 3) - 1);
    let geom = match bearing {
        Bearing::Turn => TemplateGeom::Arc {
            radius: TURN_RADIUS[i],
            angle_deg: 90.0,
            curve,
            segments: 16,
        },
        _ => TemplateGeom::Arc {
            radius: BANK_RADIUS[i],
            angle_deg: 45.0,
            curve,
            segments: 8,
        },
    };
    TemplateSpec { at, geom }
}

/// Szablon przyłożony z boku przy beczce/odsłonięciu (prostokąt jak w `TemplateCastCheck`).
fn side_box_template(direction: Direction, size: BaseSize, length: u8) -> TemplateSpec {
    let geom = if size == BaseSize::Small {
        TemplateGeom::Box {
            width: 20.0,
            length: 40.0 * f64::from(length),
        }
    } else {
        // Duże bazy: szablon leży wzdłuż boku bazy.
        TemplateGeom::Box {
            width: 40.0,
            length: 20.0,
        }
    };
    TemplateSpec {
        at: TemplateAt::side(direction),
        geom,
    }
}

/// Kierunek łuku szablonu przyłożonego z boku: do przodu (`f`) łuk skręca w stronę przodu
/// statku, do tyłu (`b`) w stronę tyłu.
const fn slant_curve(direction: Direction, slant: Slant) -> Direction {
    match slant {
        Slant::Forward => direction.opposite(),
        Slant::Backward => direction,
    }
}

/// Rozstrzygnięty ruch: trajektorie, modyfikatory i cechy (odpowiednik `info` w modzie).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spec {
    /// Trajektoria pełnego ruchu; `None` dla prędkości 0 na prostej (przesunięcie zerowe).
    full_lut: Option<&'static Lut>,
    /// Trajektoria ruchu częściowego, jeśli inna niż pełnego (beczka Talona: zwykły skręt).
    part_lut: Option<&'static Lut>,
    /// Czy ruch można wykonać częściowo (`traits.part`).
    pub part_allowed: bool,
    /// Wariant lewy (`MoveData.LeftVariant`).
    mirror: bool,
    /// Wariant wsteczny (`MoveData.ReverseVariant`).
    reverse: bool,
    final_rot: FinalRot,
    /// Prędkość 0: mod nie sprawdza kolizji ze statkami.
    pub ignore_collisions: bool,
    pub template: Option<TemplateSpec>,
}

impl Spec {
    fn new(full_lut: Option<&'static Lut>) -> Self {
        Self {
            full_lut,
            part_lut: None,
            part_allowed: false,
            mirror: false,
            reverse: false,
            final_rot: FinalRot::None,
            ignore_collisions: false,
            template: None,
        }
    }

    /// Przesunięcie dla części ruchu (`MoveData.DecodePartMove`).
    pub fn part_offset(&self, part: u16) -> Offset {
        self.fractional_offset(f64::from(part))
    }

    pub(super) fn fractional_offset(&self, part: f64) -> Offset {
        let lut = self.part_lut.or(self.full_lut);
        let raw = lut.map_or(Offset::default(), |l| construct(l, part));
        self.basic(raw)
    }

    /// Przesunięcie pełnego ruchu (`MoveData.DecodeFullMove`).
    pub fn full_offset(&self) -> Offset {
        let raw = self
            .full_lut
            .map_or(Offset::default(), |l| construct(l, f64::from(PART_MAX)));
        let mut out = self.basic(raw);
        match self.final_rot {
            FinalRot::None => {}
            FinalRot::TurnAround => out.rot += 180.0,
            FinalRot::TurnInward => {
                if out.right > 0.0 {
                    out.rot += 90.0;
                } else if out.right < 0.0 {
                    out.rot -= 90.0;
                }
            }
        }
        out
    }

    /// Modyfikatory stosowane także przy ruchu częściowym (`MoveData.ApplyBasicModifiers`).
    fn basic(&self, mut o: Offset) -> Offset {
        if self.mirror {
            o.right = -o.right;
            o.rot = -o.rot;
        }
        if self.reverse {
            o.fwd = -o.fwd;
            o.rot = -o.rot;
        }
        o
    }
}

/// Interpolacja liniowa po LUT jak `MoveData.LUT.ConstructData` (indeksy 1..=dataNum).
fn construct(lut: &Lut, part: f64) -> Offset {
    let part = part.min(f64::from(PART_MAX));
    let n = f64::from(lut.data_num);
    let mut idx = part / f64::from(PART_MAX) * n;
    if idx < 1.0 {
        idx = 1.0;
    }
    let lo = libm::floor(idx);
    let a = idx - lo;
    let b = 1.0 - a;
    // Indeks 1-based w modzie; `idx <= dataNum`, więc `ceil` nie wychodzi poza tablicę.
    let i_lo = lo as usize - 1;
    let i_hi = libm::ceil(idx) as usize - 1;
    let p_lo = lut.pos_xz[i_lo];
    let p_hi = lut.pos_xz[i_hi];
    Offset {
        right: f64::from(p_lo[0]) * b + f64::from(p_hi[0]) * a,
        fwd: f64::from(p_lo[1]) * b + f64::from(p_hi[1]) * a,
        rot: f64::from(lut.rot_y[i_lo]) * b + f64::from(lut.rot_y[i_hi]) * a,
    }
}

/// Wpis LUT dla bazy, typu ruchu (nazwa jak w modzie) i indeksu.
fn lut(size: BaseSize, kind: &str, index: u8) -> Result<&'static Lut, MoveError> {
    viper_lut::entries(size.lut_name(), kind)
        .or_else(|| super::lut_entries(size.lut_name(), kind))
        .and_then(|e| e.iter().find(|l| l.index == index))
        .ok_or(MoveError::NotForBase)
}

fn maneuver_spec(m: &Maneuver, size: BaseSize, boost: bool) -> Result<Spec, MoveError> {
    use ManeuverExtra as E;
    if boost && m.extra != E::None {
        return Err(MoveError::InvalidCombination);
    }
    match m.bearing {
        Bearing::Straight => {
            if m.direction.is_some() {
                return Err(MoveError::InvalidCombination);
            }
            if m.speed > 5 || (boost && m.speed == 0) {
                return Err(MoveError::InvalidSpeed);
            }
            let reverse = match m.extra {
                E::None | E::Koiogran => false,
                E::Reverse if m.speed > 0 => true,
                _ => return Err(MoveError::InvalidCombination),
            };
            let final_rot = if m.extra == E::Koiogran {
                FinalRot::TurnAround
            } else {
                FinalRot::None
            };
            if m.speed == 0 {
                let mut s = Spec::new(None);
                s.final_rot = final_rot;
                s.ignore_collisions = true;
                return Ok(s);
            }
            let mut s = Spec::new(Some(lut(size, "straight", m.speed)?));
            s.part_allowed = !boost;
            s.reverse = reverse;
            s.final_rot = final_rot;
            let at = if reverse {
                TemplateAt::Back
            } else {
                TemplateAt::Front
            };
            s.template = Some(straight_template(at, m.speed));
            Ok(s)
        }
        Bearing::Bank | Bearing::Turn => {
            let dir = m.direction.ok_or(MoveError::InvalidCombination)?;
            let turn = m.bearing == Bearing::Turn;
            // Obrót w miejscu: skręt z prędkością 0 albo 4 (wpisy `turn[0]` i `turn[4]` w LUT).
            if turn && (m.speed == 0 || m.speed == 4) && !boost {
                if m.extra != E::None {
                    return Err(MoveError::InvalidCombination);
                }
                let mut s = Spec::new(Some(lut(size, "turn", m.speed)?));
                s.mirror = dir == Direction::Left;
                s.ignore_collisions = m.speed == 0;
                return Ok(s);
            }
            if !(1..=3).contains(&m.speed) {
                return Err(MoveError::InvalidSpeed);
            }
            let kind = match (m.extra, turn) {
                (E::Sideslip, false) => "bankSlip",
                (E::Sideslip, true) => "turnSlip",
                (E::Talon, true) => "talon",
                (E::TalonForward, true) => "talonF",
                (E::TalonBackward, true) => "talonB",
                (E::TalonForward | E::TalonBackward | E::Koiogran, _) => {
                    return Err(MoveError::InvalidCombination);
                }
                (_, false) => "bank",
                (_, true) => "turn",
            };
            let mut s = Spec::new(Some(lut(size, kind, m.speed)?));
            s.part_allowed = !boost;
            if kind.starts_with("talon") {
                // Częściowa beczka Talona to częściowy skręt bez obrotu. W modzie ostatni punkt LUT
                // `talon*` niesie obrót 180 i przesunięcie, więc interpolacja przy części > ~990
                // dawała pośrednie kąty; tu ruch częściowy idzie po zwykłym `turn`.
                s.part_lut = Some(lut(size, "turn", m.speed)?);
            }
            s.mirror = match m.extra {
                // Ślizg: LUT modu jest zapisany dla lewej strony.
                E::Sideslip => dir == Direction::Right,
                _ => dir == Direction::Left,
            };
            s.reverse = m.extra == E::Reverse;
            s.final_rot = match (m.extra, turn) {
                (E::Segnor, _) => FinalRot::TurnAround,
                (E::Talon, false) => FinalRot::TurnInward,
                _ => FinalRot::None,
            };
            let (at, curve) = match m.extra {
                E::Reverse => (TemplateAt::Back, dir.opposite()),
                E::Sideslip => (TemplateAt::side(dir.opposite()), dir),
                _ => (TemplateAt::Front, dir),
            };
            s.template = Some(arc_template(at, m.bearing, m.speed, curve));
            Ok(s)
        }
    }
}

fn action_spec(a: &ActionMove, size: BaseSize) -> Result<Spec, MoveError> {
    use ActionMove as A;
    let small_only = || {
        if size == BaseSize::Small {
            Ok(())
        } else {
            Err(MoveError::NotForBase)
        }
    };
    let side = |direction: Direction, kind: &str, offset: RollOffset| -> Result<Spec, MoveError> {
        let mut s = Spec::new(Some(lut(size, kind, offset.index())?));
        s.mirror = direction == Direction::Left;
        Ok(s)
    };
    match *a {
        A::BarrelRoll {
            direction,
            length,
            offset,
        } => {
            let kind = match (length, size) {
                (1..=3, s) if s != BaseSize::Small => "roll",
                (1, _) => "roll",
                (2, _) => "roll2",
                (3, _) => "roll3",
                _ => return Err(MoveError::InvalidSpeed),
            };
            let mut s = side(direction, kind, offset)?;
            s.template = Some(side_box_template(direction, size, length));
            Ok(s)
        }
        A::Boost {
            bearing,
            direction,
            speed,
        } => maneuver_spec(
            &Maneuver {
                bearing,
                speed,
                direction,
                extra: ManeuverExtra::None,
            },
            size,
            true,
        ),
        A::Adjust { forward } => Ok(Spec::new(Some(lut(
            size,
            "adjust",
            if forward { 1 } else { 2 },
        )?))),
        A::Decloak { direction, offset } => {
            let mut s = side(direction, "deCloak", offset)?;
            s.template = Some(side_box_template(direction, size, 2));
            Ok(s)
        }
        A::DecloakForward => {
            let speed = if size == BaseSize::Small { 2 } else { 1 };
            maneuver_spec(&Maneuver::straight(speed), size, true)
        }
        A::ViperRoll {
            direction,
            slant,
            length,
            offset,
        } => {
            small_only()?;
            let kind = match (slant, length) {
                (Slant::Forward, 1) => "viperF",
                (Slant::Forward, 2) => "viperF2",
                (Slant::Forward, 3) => "viperF3",
                (Slant::Backward, 1) => "viperB",
                (Slant::Backward, 2) => "viperB2",
                (Slant::Backward, 3) => "viperB3",
                _ => return Err(MoveError::InvalidSpeed),
            };
            let mut s = side(direction, kind, offset)?;
            s.template = Some(arc_template(
                TemplateAt::side(direction),
                Bearing::Bank,
                length,
                slant_curve(direction, slant),
            ));
            Ok(s)
        }
        A::ViperTurnRoll {
            direction,
            slant,
            offset,
        } => {
            small_only()?;
            let kind = match slant {
                Slant::Forward => "viperTurnF",
                Slant::Backward => "viperTurnB",
            };
            let mut s = side(direction, kind, offset)?;
            s.template = Some(arc_template(
                TemplateAt::side(direction),
                Bearing::Turn,
                1,
                slant_curve(direction, slant),
            ));
            Ok(s)
        }
        A::EchoDecloak {
            direction,
            slant,
            offset,
        } => {
            small_only()?;
            let kind = match slant {
                Slant::Forward => "echoF",
                Slant::Backward => "echoB",
            };
            let mut s = side(direction, kind, offset)?;
            s.template = Some(arc_template(
                TemplateAt::side(direction),
                Bearing::Bank,
                2,
                slant_curve(direction, slant),
            ));
            Ok(s)
        }
        A::EchoDecloakForward { direction } => {
            maneuver_spec(&Maneuver::bank(direction, 2), size, true)
        }
    }
}

pub(crate) fn spec(m: Move, size: BaseSize) -> Result<Spec, MoveError> {
    match m {
        Move::Maneuver(m) => maneuver_spec(&m, size, false),
        Move::Action(a) => action_spec(&a, size),
    }
}

// ---------------------------------------------------------------------------------------------
// API

/// Trajektoria pełnego ruchu z LUT (prawa strona, bez modyfikatorów).
/// `Ok(None)` dla ruchu bez przesunięcia (prosta 0, koiogran 0).
pub fn trajectory(m: impl Into<Move>, size: BaseSize) -> Result<Option<&'static Lut>, MoveError> {
    Ok(spec(m.into(), size)?.full_lut)
}

/// Czy ruch można wykonać częściowo (manewry z tarczy z prędkością 1+, bez obrotu w miejscu).
pub fn allows_partial(m: impl Into<Move>, size: BaseSize) -> Result<bool, MoveError> {
    Ok(spec(m.into(), size)?.part_allowed)
}

/// Poza po wykonaniu części `part` (0..=1000) ruchu, bez modyfikatorów końcowych
/// (koiogran, Segnor i Talon nie obracają). Odpowiednik `MoveModule.GetPartMove`.
pub fn pose_along(
    start: Pose,
    m: impl Into<Move>,
    size: BaseSize,
    part: u16,
) -> Result<Pose, MoveError> {
    Ok(apply(start, spec(m.into(), size)?.part_offset(part)))
}

/// Poza po pełnym ruchu bez sprawdzania kolizji. Odpowiednik `MoveModule.GetFullMove`.
pub fn final_pose(start: Pose, m: impl Into<Move>, size: BaseSize) -> Result<Pose, MoveError> {
    Ok(apply(start, spec(m.into(), size)?.full_offset()))
}

/// Kształt szablonu ruchu przyłożonego do statku w pozie `start` (`None`: ruch bez szablonu,
/// np. prosta 0, obrót w miejscu, przesunięcie `a1`/`a2`).
pub fn template_shape(
    start: Pose,
    m: impl Into<Move>,
    size: BaseSize,
) -> Result<Option<Shape>, MoveError> {
    Ok(spec(m.into(), size)?
        .template
        .map(|t| template_world(start, size, &t)))
}
