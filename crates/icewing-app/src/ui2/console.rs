//! Konsola statku (D4, D8, krok UI.4): zadokowana na dole, zastępuje menu przy statku.
//!
//! Lewy klik w statek, zakładkę eskadry, wiersz kolejki albo klawisz `1`-`8`/`Tab` wybiera
//! statek; konsola pokazuje wybrany statek i nie znika po kliknięciu obok (wybór zdejmuje
//! drugi `Esc`). Od lewej: tożsamość (inicjatywa, nazwa, ataki, zwinność, kadłub i tarcze, Moc i ładunki,
//! żetony), potem zakładki `Fly` | `Attack` | `Tokens` | `Measure` | `More`.
//!
//! Decyzje użytkownika (PLAN.md, "Bramka UI.1" i "Po poprawkach UI.1", wiążące):
//! - karty i stan widać zawsze; przyciski manewru, akcji i ataku są tylko w kroku, w którym
//!   ten statek ich używa (manewr w jego aktywacji, akcje po jego ruchu, atak w jego kolejce
//!   walki); rzeczy rzadkie zawsze w `More`;
//! - klik w niedozwoloną rzecz daje toast z powodem z `rules::check`. Po wybraniu
//!   ataku gracz dostaje listę legalnych celów (decyzja z 28.12.2026);
//! - zakładka zmienia się sama tylko przy wyborze statku i przy zmianie fazy
//!   ([`next_tab`]); zdarzenia w grze jej nie zmieniają.
//!
//! Rozszerzenia (D8, jedyny sposób dokładania UI): [`Section`] (zakładka, kolejność,
//! widoczność, rysowanie z `&mut World`) i [`Takeover`] (widok zastępujący całą konsolę, gdy
//! trwa coś obowiązkowego; wygrywa najwyższy priorytet). Rejestracja: [`ConsoleExt`].
//! W zakładce pierwsza widoczna sekcja jest lewą kolumną, kolejne układają się pionowo
//! w prawej (przewijanej) kolumnie.
//!
//! Konsola to system wyłączny: kontekst egui głównego okna jest klonowany z komponentu
//! `EguiContext`; sekcje czytają grę przez [`with_ctx`], który zbiera polecenia i komunikaty
//! i wysyła je po rysowaniu (bez trzymania pożyczki `Game`).

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};
use bevy_egui::{EguiContext, PrimaryEguiContext};
use icewing_core::action::Action;
use icewing_core::geometry::{Maneuver, ObjectId};
use icewing_core::rules::{self, Weapon};
use icewing_core::squad::Difficulty;
use icewing_core::state::{ActionKind, Counter, GameState, Phase, PlayerId, Ship as StateShip};
use icewing_net::Session;

use super::UiPanels;
use super::hotkeys::UiCmd;
use super::icons::Sym;
use super::layout::Layout;
use super::theme;
use super::tutorial::{Target, mark};
use super::widgets::{self as w, Unit};
use crate::data_update::{AppSettings, CameraControls};
use crate::game::{Game, GameCmd, GameInbox, TOAST_SECONDS, Toast};
use crate::move_preview::AlignPreview;
use crate::pack::Pack;
use crate::table::{SelectGameShip, Selection};
use crate::testships;
use crate::text as t;

pub(crate) mod manual;
pub(super) mod setup;
mod targets;

// --- Interfejs rozszerzeń (D8) ------------------------------------------------------------------

/// Zakładka konsoli.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Tab {
    #[default]
    Fly,
    Attack,
    Tokens,
    Measure,
    More,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Fly, Tab::Attack, Tab::Tokens, Tab::Measure, Tab::More];
    /// Zakładki statku przeciwnika (bez ataku).
    pub const OPPONENT: [Tab; 4] = [Tab::Fly, Tab::Tokens, Tab::Measure, Tab::More];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Fly => t::TAB_FLY,
            Tab::Attack => t::TAB_ATTACK,
            Tab::Tokens => t::TAB_TOKENS,
            Tab::Measure => t::TAB_MEASURE,
            Tab::More => t::TAB_MORE,
        }
    }

    /// Zakładka po nazwie (krok skryptu `ConsoleTab`), wielkość liter bez znaczenia.
    pub fn parse(name: &str) -> Option<Tab> {
        Tab::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name.trim()))
    }

    fn list(own: bool) -> &'static [Tab] {
        if own { &Tab::ALL } else { &Tab::OPPONENT }
    }
}

/// Kontekst sekcji: wybrany statek i kto patrzy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionCx {
    pub ship: ObjectId,
    pub me: PlayerId,
    pub own: bool,
}

/// Sekcja zakładki konsoli.
#[derive(Clone, Copy)]
pub struct Section {
    pub id: &'static str,
    pub tab: Tab,
    pub order: u16,
    pub visible: fn(&World, &SectionCx) -> bool,
    pub ui: fn(&mut World, &mut Ui, &SectionCx),
}

/// Widok zastępujący konsolę, gdy trwa coś obowiązkowego (np. walka w 12b).
#[derive(Clone, Copy)]
pub struct Takeover {
    pub id: &'static str,
    pub priority: u8,
    pub active: fn(&World) -> bool,
    pub ui: fn(&mut World, &mut Ui),
}

/// Zarejestrowane sekcje w kolejności (zakładka, `order`, `id`).
#[derive(Resource, Default, Clone)]
pub struct ConsoleSections(Vec<Section>);

impl ConsoleSections {
    pub fn add(&mut self, s: Section) {
        self.0.push(s);
        self.0.sort_by_key(|s| (s.tab, s.order, s.id));
    }

    /// Sekcje zakładki w kolejności `order`.
    pub fn for_tab(&self, tab: Tab) -> Vec<Section> {
        self.0.iter().filter(|s| s.tab == tab).copied().collect()
    }
}

/// Zarejestrowane widoki zastępujące.
#[derive(Resource, Default, Clone)]
pub struct ConsoleTakeovers(Vec<Takeover>);

impl ConsoleTakeovers {
    pub fn add(&mut self, t: Takeover) {
        self.0.push(t);
    }

    /// Aktywny widok o najwyższym priorytecie (przy równym: zarejestrowany wcześniej).
    pub fn active(&self, world: &World) -> Option<Takeover> {
        // While editing a shared draft the combat trays live on the Attack tab.
        // The player can still reach every other tab without closing the attack.
        if world
            .get_resource::<Game>()
            .is_some_and(crate::manual::active)
        {
            return None;
        }
        let mut best: Option<Takeover> = None;
        for t in &self.0 {
            if (t.active)(world) && best.is_none_or(|b| t.priority > b.priority) {
                best = Some(*t);
            }
        }
        best
    }
}

/// Rejestracja sekcji i widoków zastępujących (jedna linia w pluginie etapu).
pub trait ConsoleExt {
    fn add_console_section(&mut self, s: Section) -> &mut Self;
    fn add_console_takeover(&mut self, t: Takeover) -> &mut Self;
}

impl ConsoleExt for App {
    fn add_console_section(&mut self, s: Section) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<ConsoleSections>()
            .add(s);
        self
    }

    fn add_console_takeover(&mut self, t: Takeover) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<ConsoleTakeovers>()
            .add(t);
        self
    }
}

// --- Stan konsoli -----------------------------------------------------------------------------

/// Wybór celu na stole po kliknięciu przycisku (atak, akcja z celem).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// `Attack`: klik w statek lub obiekt zdalny przeciwnika deklaruje atak.
    Attack(ObjectId),
    /// Klik w kartę broni wiąże ją z pojedynczą deklaracją, także ataku dodatkowego.
    CardAttack { ship: ObjectId, card: u8 },
    /// Akcja z celem (namierzenie, zagłuszenie, koordynacja).
    Action {
        ship: ObjectId,
        kind: ActionKind,
        difficulty: Difficulty,
    },
}

impl Pick {
    pub fn ship(self) -> ObjectId {
        match self {
            Pick::Attack(s) | Pick::CardAttack { ship: s, .. } | Pick::Action { ship: s, .. } => s,
        }
    }
}

/// Rozwinięty wiersz szczegółów pod paskiem akcji (kierunek ruchu, strona wzmocnienia,
/// karta do przeładowania).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Move(crate::ship_moves::MoveSet, Option<Difficulty>),
    /// Otwarta tarcza do SLAM. Kolor akcji jest niezależny od koloru manewru.
    Slam(Difficulty),
    Reinforce(Difficulty),
    RotateArc(Difficulty),
    Reload(Difficulty),
}

/// Widok konsoli: statek i faza (zmiana któregoś = zakładka domyślna).
pub type View = (ObjectId, Phase, u16);

/// Faza, runda i kolejka (zmiana rozbraja wybór celu).
type TurnKey = (Phase, u16, Vec<rules::QueueItem>);

/// Shift dotyczy tylko rozstrzygnięcia remisu najkrótszych linii ataku.
#[derive(Debug, Clone, Copy)]
pub struct TargetClick {
    pub target: ObjectId,
    pub shift: bool,
}

impl TargetClick {
    fn attack(self, ship: ObjectId, weapon: Weapon) -> Action {
        let target = self.target;
        if self.shift {
            Action::EngageObstructed {
                ship,
                target,
                weapon,
            }
        } else {
            Action::Engage {
                ship,
                target,
                weapon,
            }
        }
    }
}

/// Stan konsoli (lokalny, nie wchodzi do gry).
#[derive(Resource, Debug, Default)]
pub struct ConsoleState {
    pub tab: Tab,
    setup_heading: Option<setup::Heading>,
    /// Remember the transition from the combat takeover only once per draft.
    manual_id: Option<[u8; 16]>,
    /// Zwinięta przez gracza. Wybór statku i zawartość zakładek pozostają aktywne.
    pub collapsed: bool,
    /// Zakładka ostatnio wybrana przez gracza (domyślna poza Planning/Activation/Engagement).
    pub last_used: Tab,
    view: Option<View>,
    /// Zakładka ze skryptu (`ConsoleTab`, `ExpandMenu`): stosowana po wyborze statku.
    pub tab_request: Option<Tab>,
    /// Rozwinięcie sekcji `All moves` i `Other maneuver` ze skryptu (`ExpandMenu`).
    pub more_request: Option<(bool, bool)>,
    pub pick: Option<Pick>,
    targets: Option<targets::List>,
    /// Klik w kartę obsługiwany razem z klawiszem A po odświeżeniu widoku.
    pub arm_card: Option<(ObjectId, u8)>,
    /// Łuk broni głównej wybrany w konsoli; `None` = pierwszy z celem w łuku i zasięgu.
    pub weapon: Option<Weapon>,
    /// Kolor w `Other maneuver` (`None`: z tarczy).
    pub other_color: Option<Difficulty>,
    /// Ostatni własny wybór na tarczy, zanim host go potwierdzi (u gościa wybór nie miga).
    pub picked: Option<(ObjectId, Maneuver)>,
    pub detail: Option<(ObjectId, Detail)>,
    pub(super) action_menu: Option<std::sync::Arc<super::action_bar::ActionMenu>>,
    /// Zadeklarowana akcja scenariusza czeka na wybór celu, niezależnie od zakładki.
    pub(super) scenario: Option<(icewing_core::state::GameId, u16, ObjectId)>,
    pub(super) tallon: Option<super::dial::TallonChoice>,
    /// Polecenia konsoli z tej klatki (tarcza, atak, anulowanie).
    pub keys: Vec<UiCmd>,
    pub(crate) ability: super::ability::Picking,
    /// Kliknięte cele na stole (wrzuca `table.rs`).
    pub target_clicks: Vec<TargetClick>,
    /// Rozstrzygnięcie kliknięcia w nałożone obiekty, ważne do zmiany stanu.
    target_overlap: Option<(u64, Option<Pick>, Vec<TargetClick>)>,
    /// Zdjęcie wyboru (drugi `Esc`, krok `CloseMenu`).
    pub deselect: bool,
    turn_key: Option<TurnKey>,
}

impl ConsoleState {
    /// Trwa wybór celu na stole (stół nie zmienia wtedy wyboru statku).
    pub fn picking(&self) -> bool {
        self.ability.active || self.pick.is_some()
    }

    pub fn locking(&self) -> bool {
        if self.ability.active {
            return self.ability.objects;
        }
        matches!(
            self.pick,
            Some(Pick::Action {
                kind: ActionKind::Lock,
                ..
            })
        )
    }

    fn coordinating(&self) -> bool {
        !self.ability.active
            && matches!(
                self.pick,
                Some(Pick::Action {
                    kind: ActionKind::Coordinate,
                    ..
                })
            )
    }

    pub(super) fn attacking(&self) -> bool {
        !self.ability.active && matches!(self.pick, Some(Pick::Attack(_) | Pick::CardAttack { .. }))
    }

    pub fn target_exists(&self, st: &GameState, id: ObjectId) -> bool {
        st.ship(id).is_some()
            || (self.attacking() && st.devices.remote(id).is_some())
            || (self.coordinating() && st.devices.remote(id).is_some_and(|d| d.kind.is_team()))
            || (self.locking() && st.lock_target(id))
            || (self.obstacle_choice(st)
                && (st.obstacles.on_table(id)
                    || st
                        .devices
                        .token(id)
                        .is_some_and(|d| d.kind.obstacle().is_some())))
    }

    fn obstacle_choice(&self, st: &GameState) -> bool {
        self.ability.active
            && st
                .devices
                .choice
                .as_ref()
                .is_some_and(|c| matches!(c.prompt, rules::devices::DevicePrompt::Seismic(_)))
    }

    /// Startujemy od obiektów rzeczywiście trafionych kursorem. Statek może
    /// zasłonić całe urządzenie, także przy oglądaniu stołu z góry.
    pub fn point_targets(
        &self,
        st: &GameState,
        p: icewing_core::geometry::Vec2,
        ship: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        let mut hits = Vec::new();
        if !self.obstacle_choice(st) {
            hits.extend(ship);
        }
        if self.locking() || self.obstacle_choice(st) || self.attacking() || self.coordinating() {
            hits.extend(
                crate::measure::devices::at_point(st, p).filter(|&id| self.target_exists(st, id)),
            );
        }
        if (self.locking() || self.obstacle_choice(st))
            && let Some(t) = crate::measure::obstacles::at_point(st, p)
        {
            hits.push(t.id);
        }
        hits
    }

    fn can_choose_overlap(&self, st: &GameState) -> bool {
        self.locking() || self.attacking() || self.obstacle_choice(st) || self.coordinating()
    }

    pub fn point_click(&mut self, st: &GameState, hits: Vec<ObjectId>, shift: bool) {
        self.target_overlap = None;
        // Preferencja linii ataku pochodzi z kliknięcia na stole, nie z menu.
        let clicks = hits.into_iter().map(|target| TargetClick { target, shift });
        if clicks.len() == 1 {
            self.target_clicks.extend(clicks);
        } else if clicks.len() > 1 && self.can_choose_overlap(st) {
            self.target_overlap =
                Some((crate::game::table_revision(st), self.pick, clicks.collect()));
        }
    }

    fn overlap_choices(&mut self, st: &GameState) -> Option<&[TargetClick]> {
        let (revision, pick, _) = self.target_overlap.as_ref()?;
        if *revision != crate::game::table_revision(st)
            || *pick != self.pick
            || !self.can_choose_overlap(st)
            || self.keys.contains(&UiCmd::Cancel)
        {
            self.target_overlap = None;
            return None;
        }
        self.target_overlap
            .as_ref()
            .map(|(_, _, clicks)| clicks.as_slice())
    }

    /// Widok tej klatki. Przy zmianie (inny statek, faza, runda) zakładka domyślna, a wybory
    /// sekcji (broń ataku, kolor `Other maneuver`, wiersz szczegółów) od zera: należały do
    /// poprzedniego widoku, a indeks broni innego statku wskazałby tu inną broń.
    fn set_view(&mut self, view: View, own: bool) {
        let now = Some(view);
        if self.view != now {
            self.weapon = None;
            self.other_color = None;
            self.detail = None;
        }
        self.tab = next_tab(self.tab, self.last_used, self.view, now, own);
        self.view = now;
    }
}

/// Zakładka domyślna dla fazy (D4): Planning i Activation -> `Fly`, Engagement -> `Attack`
/// (statek przeciwnika: `Fly`), pozostałe -> ostatnio używana.
pub fn default_tab(phase: Phase, last_used: Tab, own: bool) -> Tab {
    let tab = match phase {
        Phase::Planning | Phase::Activation => Tab::Fly,
        Phase::Engagement => Tab::Attack,
        Phase::Setup | Phase::System | Phase::End => last_used,
    };
    if Tab::list(own).contains(&tab) {
        tab
    } else {
        Tab::Fly
    }
}

/// Zakładka po klatce: zmienia się tylko, gdy zmienił się widok (inny statek albo faza).
pub fn next_tab(cur: Tab, last_used: Tab, prev: Option<View>, now: Option<View>, own: bool) -> Tab {
    match now {
        Some(v) if prev != now => default_tab(v.1, last_used, own),
        _ => cur,
    }
}

// --- Kontekst sekcji --------------------------------------------------------------------------

/// Gra i stan konsoli w czasie rysowania sekcji; polecenia i komunikaty idą po rysowaniu.
pub struct Ctx<'a> {
    pub s: &'a Session,
    pub controls: CameraControls,
    pub names: &'a t::PlayerNames,
    pub cs: &'a mut ConsoleState,
    pub pack: &'a Pack,
    pub preview: &'a mut AlignPreview,
    pub out: Vec<GameCmd>,
    pub toasts: Vec<String>,
}

impl Ctx<'_> {
    /// Zasady pozwalają (pełna kontrola rdzenia na kopii stanu); inaczej toast z powodem.
    pub fn allowed(&mut self, a: &Action) -> bool {
        let st = self.s.state();
        let me = self.s.me();
        let policy = if self.s.is_live_game() {
            rules::validate_live(st, me, a)
        } else {
            Ok(())
        };
        match policy.and_then(|_| rules::check(st, me, a)) {
            Ok(()) => true,
            Err(e) => {
                self.toasts.push(t::rejected_action(self.s.state(), a, &e));
                false
            }
        }
    }

    /// Akcja do sesji, jeśli zasady pozwalają; inaczej toast.
    pub fn propose(&mut self, a: Action) -> bool {
        let ok = self.allowed(&a);
        if ok {
            self.out.push(GameCmd::Propose(a));
        }
        ok
    }

    /// Toast z gotowym tekstem (np. brak celu).
    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(text.into());
    }
}

/// Uruchamia `f` z grą, stanem konsoli, paczką i podglądem wyrównania; po nim wysyła
/// polecenia do skrzynki gry i dokłada toasty. `None` bez sesji.
pub fn with_ctx<R>(world: &mut World, f: impl FnOnce(&mut Ctx) -> R) -> Option<R> {
    let (r, out, toasts) = world.resource_scope(|world, game: Mut<Game>| {
        let s = game.session.as_ref()?;
        Some(world.resource_scope(|world, mut cs: Mut<ConsoleState>| {
            world.resource_scope(|world, mut preview: Mut<AlignPreview>| {
                let pack = world.resource::<Pack>();
                let mut cx = Ctx {
                    s,
                    controls: world.resource::<AppSettings>().camera_controls,
                    names: &game.names,
                    cs: &mut cs,
                    pack,
                    preview: &mut preview,
                    out: Vec::new(),
                    toasts: Vec::new(),
                };
                let r = f(&mut cx);
                (r, cx.out, cx.toasts)
            })
        }))
    })?;
    if !out.is_empty() {
        world.resource_mut::<GameInbox>().0.extend(out);
    }
    if !toasts.is_empty() {
        let mut g = world.resource_mut::<Game>();
        for text in toasts {
            info!("console: {text}");
            g.toasts.push(Toast {
                text,
                left: TOAST_SECONDS,
            });
        }
    }
    Some(r)
}

// --- Plugin -----------------------------------------------------------------------------------

pub struct ConsolePlugin;

// Egui uwzględnia warstwę modalną od następnej klatki. W klatce deklaracji
// i pierwszego pomiaru odrzucamy też ewentualne kliknięcie w panel pod spodem.
// Po wskazaniu celu scenario_choice od razu zdejmuje tę blokadę.
fn guard_scenario(cs: Res<ConsoleState>, mut inbox: ResMut<GameInbox>) {
    if cs.scenario.is_some() || cs.tallon.is_some() {
        inbox.0.retain(|cmd| match cmd {
            GameCmd::Propose(a) => matches!(a, Action::Chat { .. }),
            GameCmd::Roll(_)
            | GameCmd::RollTo(..)
            | GameCmd::Reveal(_)
            | GameCmd::CommitDial(..)
            | GameCmd::CommitCondition(_)
            | GameCmd::PlaceTestShip(_) => false,
            _ => true,
        });
    }
}

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<super::combat::Selection>()
            .add_console_takeover(super::combat::PANEL)
            .init_resource::<ConsoleState>()
            .init_resource::<ConsoleSections>()
            .init_resource::<ConsoleTakeovers>()
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                (console_ui.in_set(UiPanels), guard_scenario.after(UiPanels)),
            );
        // Sekcje wbudowane: tarcza i przycisk główny, pasek akcji z ruchami, atak, `More`.
        app.add_console_section(Section {
            id: "dial",
            tab: Tab::Fly,
            order: 10,
            visible: |_, _| true,
            ui: super::dial::fly_section,
        })
        .add_console_section(Section {
            id: "actions",
            tab: Tab::Fly,
            order: 20,
            visible: super::action_bar::visible,
            ui: super::action_bar::section,
        })
        .add_console_section(Section {
            id: "setup_heading",
            tab: Tab::Fly,
            order: 5,
            visible: setup::visible,
            ui: setup::section,
        })
        .add_console_section(Section {
            id: "attack",
            tab: Tab::Attack,
            order: 10,
            visible: |_, sc| sc.own,
            ui: super::more::attack_section,
        })
        .add_console_section(Section {
            id: "more",
            tab: Tab::More,
            order: 10,
            visible: |_, _| true,
            ui: super::more::more_section,
        });
    }
}

/// Kontekst egui głównego okna (klon: `egui::Context` jest współdzielony).
pub(super) fn egui_ctx(world: &mut World) -> Option<egui::Context> {
    let mut q = world.query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>();
    let mut c = q.single_mut(world).ok()?;
    Some(c.get_mut().clone())
}

/// Wybrany statek gry prosto ze stołu (lustro `Selected` bywa o klatkę spóźnione).
fn table_selection(world: &World) -> Option<ObjectId> {
    world
        .resource::<Selection>()
        .0
        .and_then(|e| world.get::<crate::table::Ship>(e))
        .and_then(|s| s.game)
        .or_else(|| world.get_resource::<Game>().and_then(manual::attack_ship))
}

/// Rozliczenie ataku zajmuje konsolę. Akcja lub atak przyznane przez kartę
/// mogą wymagać jej przycisków po wybraniu odpowiedniego statku.
pub(super) fn can_collapse(st: &GameState, id: ObjectId) -> bool {
    use rules::ability::Wait;
    st.attack.is_none()
        && !matches!(
            st.abilities.runs.last().and_then(|f| f.wait.as_ref()),
            Some((_, Wait::Action { ship, .. } | Wait::Attack { ship, .. })) if *ship == id
        )
}

/// Widok zastępujący ma pierwszeństwo, także bez wyboru lub po zwinięciu.
pub fn shown(world: &World) -> bool {
    let collapsed = world.resource::<ConsoleState>().collapsed;
    let ship = table_selection(world).is_some_and(|id| {
        world
            .resource::<Game>()
            .state()
            .is_some_and(|st| st.ship(id).is_some() && (!collapsed || !can_collapse(st, id)))
    });
    ship || world
        .get_resource::<ConsoleTakeovers>()
        .is_some_and(|list| list.active(world).is_some())
}

/// System konsoli (wyłączny).
pub fn console_ui(world: &mut World) {
    let Some(ctx) = egui_ctx(world) else {
        return;
    };
    if !theme::fonts_ready(&ctx) {
        return;
    }
    let selected = table_selection(world);
    let pending_select = world.resource::<SelectGameShip>().0.is_some();
    let layout = *world.resource::<Layout>();
    let dice = world.resource_scope(|world, mut selection: Mut<super::combat::Selection>| {
        if let Some(st) = world.resource::<Game>().state() {
            selection.sync(st);
        }
        selection.dice.clone()
    });
    let editing_table = crate::manual::active(world.resource::<Game>());
    let Some(sc) = with_ctx(world, |cx| {
        if rules::mission::conceded(cx.s.state()).is_some() {
            cx.cs.pick = None;
            cx.cs.ability = Default::default();
            cx.cs.keys.clear();
            cx.cs.target_clicks.clear();
            return None;
        }
        if cx.cs.setup_heading.is_some()
            && (editing_table
                || selected
                    .and_then(|id| cx.cs.setup_heading(cx.s.state(), id))
                    .is_none())
        {
            cx.cs.setup_heading = None;
        }
        if editing_table {
            return manual::prepare(cx, selected, pending_select);
        }
        super::action_bar::scenario_choice(&ctx, cx);
        super::dial::tallon_choice(&ctx, cx);
        super::ability::show(&ctx, cx, &dice, layout.center);
        target_overlap(&ctx, cx);
        let selection = prepare(cx, selected, pending_select);
        team_controls(&ctx, cx, layout.center);
        targets::show(&ctx, cx, layout.center);
        selection
    }) else {
        return;
    };
    if std::mem::take(&mut world.resource_mut::<ConsoleState>().deselect) {
        world.resource_mut::<Selection>().0 = None;
        world.resource_mut::<SelectGameShip>().0 = None;
    }
    let takeover = {
        let list = world.resource::<ConsoleTakeovers>().clone();
        list.active(world)
    };
    let th = theme::get();
    let frame = w::panel_frame(th).corner_radius(egui::CornerRadius {
        nw: 0,
        ne: th.r.panel,
        sw: th.r.panel,
        se: th.r.panel,
    });
    // Konsola wysuwa się od dołu (P-D2): panel w pełnym rozmiarze, górą przy widocznej części
    // z układu; schowana (wysokość zero) nie jest rysowana.
    if layout.console.height() <= 0.0 {
        return;
    }
    let rect = layout.console_panel();
    // Widok zastępujący liczy się jako konsola widoczna, także bez wybranego statku.
    let sc = match (sc, takeover) {
        (Some(sc), _) => sc,
        (None, Some(tk)) => {
            w::panel_at(&ctx, Id::new("ui2_console"), rect, frame, |ui| {
                ui.push_id(tk.id, |ui| (tk.ui)(world, ui));
            });
            return;
        }
        // Wybór zdjęty, konsola jeszcze zjeżdża: sam pusty panel.
        (None, None) => {
            w::panel_at(&ctx, Id::new("ui2_console"), rect, frame, |_| {});
            return;
        }
    };
    w::panel_at(&ctx, Id::new("ui2_console"), rect, frame, |ui| {
        if let Some(tk) = takeover {
            ui.push_id(tk.id, |ui| (tk.ui)(world, ui));
            return;
        }
        if crate::mobile::touch_ui() {
            ui.spacing_mut().item_spacing.y = 4.;
            // Pin all tabs. A newly opened action window starts at the top even
            // when the player was looking at the last rows of the dial.
            tabs_row(world, ui, &sc);
            let cs = world.resource::<ConsoleState>();
            let actions =
                cs.tab == Tab::Fly && (editing_table || super::action_bar::visible(world, &sc));
            // Reserve a gutter so the floating scrollbar doesn't cover the dial status.
            let width = (ui.available_width() - 12.).max(1.);
            egui::ScrollArea::both()
                .id_salt(("touch_body", cs.view, cs.tab, actions))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(width);
                    let name = world
                        .resource::<Game>()
                        .state()
                        .map(|st| t::ship_label(st, sc.ship))
                        .unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = 20.;
                        ui.label(RichText::new(name).font(th.body_strong()));
                        if !editing_table {
                            with_ctx(world, |cx| super::dial::status_and_primary(ui, cx, &sc));
                        }
                    });
                    tab_body(world, ui, &sc);
                    ui.separator();
                    identity_panel(world, ui, &sc);
                });
            return;
        }
        let inner_h = ui.available_height();
        // Inny statek: treść przenika (D7); zakładki i przyciski działają od razu.
        let swap = super::anim::swap(ui.ctx(), Id::new("ui2_console_swap"), u64::from(sc.ship));
        if swap < 1.0 {
            ui.set_opacity(swap);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.md;
            ui.vertical(|ui| {
                ui.set_width(IDENTITY_W - th.sp.md);
                stats_scroll(sc.ship, inner_h).show(ui, |ui| identity_panel(world, ui, &sc));
            });
            w::divider_v(ui, inner_h);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = th.sp.sm;
                tabs_row(world, ui, &sc);
                tab_body(world, ui, &sc);
            });
        });
    });
}

/// Szerokość kolumny tożsamości.
const IDENTITY_W: f32 = 170.0;

fn team_turn(st: &GameState, id: ObjectId) -> (bool, bool) {
    if st.attack.is_some() {
        return (false, false);
    }
    (
        matches!(st.phase, Phase::Activation | Phase::Engagement)
            && st.abilities.phase_start
            && st.devices.team_pending(id),
        st.phase == Phase::Engagement && rules::is_current(st, id),
    )
}

pub(super) fn team_buttons(
    ui: &mut Ui,
    s: &Session,
    d: &rules::devices::Device,
    cs: &mut ConsoleState,
    out: &mut Vec<GameCmd>,
) -> bool {
    use icewing_core::geometry::{
        Direction::{Left, Right},
        Maneuver,
    };
    let st = s.state();
    let (moving, firing) = team_turn(st, d.id);
    let mut clicked = false;
    ui.add_enabled_ui(s.pending_proposals() == 0, |ui| {
        if moving {
            let first = st.first_player.unwrap_or(PlayerId::Host);
            if first != d.owner
                && st
                    .devices
                    .tokens
                    .iter()
                    .any(|t| t.owner == first && st.devices.team_pending(t.id))
            {
                ui.label("Waiting for the first player’s commandos");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for (name, template) in [
                        ("Turn 1 L", Some(Maneuver::turn(Left, 1))),
                        ("Straight 2", Some(Maneuver::straight(2))),
                        ("Turn 1 R", Some(Maneuver::turn(Right, 1))),
                        ("Stay", None),
                    ] {
                        if ui.button(name).clicked() {
                            out.push(GameCmd::Propose(Action::RelocateTeam {
                                device: d.id,
                                template,
                            }));
                            clicked = true;
                        }
                    }
                });
            }
        }
        if firing {
            ui.horizontal(|ui| {
                let shot = Pick::Attack(d.id);
                if ui
                    .add_enabled(
                        d.charges > 0,
                        egui::Button::new("Attack").selected(cs.pick == Some(shot)),
                    )
                    .clicked()
                {
                    cs.pick = (cs.pick != Some(shot)).then_some(shot);
                    clicked = true;
                }
                if ui.button("Pass").clicked() {
                    cs.pick = None;
                    out.push(GameCmd::Propose(Action::Pass { ship: d.id }));
                    clicked = true;
                }
            });
        }
    });
    clicked
}

/// Oddział nie ma karty statku ani własnej konsoli.
fn team_controls(ctx: &egui::Context, cx: &mut Ctx, center: egui::Rect) {
    let st = cx.s.state();
    let mut teams = st
        .devices
        .tokens
        .iter()
        .filter(|d| {
            d.owner == cx.s.me() && d.kind.is_team() && team_turn(st, d.id) != (false, false)
        })
        .peekable();
    if teams.peek().is_none() || cx.cs.attacking() {
        return;
    }
    // Leave room for event messages on the left and the selected ship below.
    let width = center.width().clamp(220., 310.);
    egui::Window::new("Commandos")
        .default_pos(egui::pos2(
            (center.right() - width - 18.).max(center.left()),
            center.top(),
        ))
        .default_size(vec2(width, 164.))
        .order(egui::Order::Foreground)
        .vscroll(true)
        .show(ctx, |ui| {
            for d in teams {
                ui.strong(format!("{} #{} · {}/2", d.kind.name(), d.id, d.charges));
                team_buttons(ui, cx.s, d, cx.cs, &mut cx.out);
            }
        });
}

pub(super) fn legal_bonus_target(s: &Session, pick: Pick, target: ObjectId) -> bool {
    let Pick::CardAttack { ship, card } = pick else {
        return false;
    };
    let action = Action::Engage {
        ship,
        target,
        weapon: Weapon::Card { card },
    };
    (!s.is_live_game() || rules::validate_live(s.state(), s.me(), &action).is_ok())
        && rules::check(s.state(), s.me(), &action).is_ok()
}

fn prepare(cx: &mut Ctx, selected: Option<ObjectId>, pending_select: bool) -> Option<SectionCx> {
    let s = cx.s;
    let st = s.state();
    let me = s.me();
    // Zmiana fazy, rundy albo kolejki rozbraja wybór celu.
    let turn_key = (st.phase, st.round, rules::live_queue(st));
    if cx.cs.turn_key.as_ref() != Some(&turn_key) {
        cx.cs.pick = None;
        cx.cs.turn_key = Some(turn_key);
    }
    if s.is_live_game()
        && cx
            .cs
            .pick
            .is_some_and(|p| !crate::measure::pick_window(st, me, p))
    {
        cx.cs.pick = None;
        cx.cs.target_clicks.clear();
    }
    if let Some((id, Detail::Slam(_))) = cx.cs.detail
        && !super::action_bar::action_window(s, id)
    {
        cx.cs.detail = None;
    }
    if cx.cs.picked.is_some() && s.pending_proposals() == 0 {
        cx.cs.picked = None;
    }
    let ship = selected.filter(|id| st.ship(*id).is_some());
    if let Some(id) = ship
        && cx.cs.view != Some((id, st.phase, st.round))
    {
        cx.cs.weapon = None;
    }
    // Wybór celu i podgląd należą do wybranego statku (prośba o wybór w drodze: czekamy).
    if !pending_select {
        if cx.cs.pick.is_some_and(|p| {
            let team = matches!(p, Pick::Attack(id) if st.devices.remote(id).is_some_and(|d| d.kind.is_team() && d.owner == me && rules::is_current(st,id)));
            Some(p.ship()) != ship && !team && rules::ability::attack_grant(st,p.ship()).is_none()
        }) {
            cx.cs.pick = None;
        }
        if cx.preview.0.is_some_and(|(s, ..)| {
            Some(s) != ship && rules::ability::pending_decloak(st) != Some(s)
        }) {
            cx.preview.0 = None;
        }
        if cx.cs.detail.is_some_and(|(s, _)| Some(s) != ship) {
            cx.cs.detail = None;
        }
    }
    if st.attack.is_some() {
        cx.cs.pick = None;
        cx.cs.arm_card = None;
        cx.cs.target_clicks.clear();
        cx.cs.keys.clear();
        return None;
    }
    if let Some((id, card)) = cx.cs.arm_card.take()
        && (ship == Some(id) || pending_select)
    {
        super::more::arm_weapon(cx, Pick::CardAttack { ship: id, card });
    }
    for target in std::mem::take(&mut cx.cs.target_clicks) {
        target_click(cx, target);
    }
    for key in std::mem::take(&mut cx.cs.keys) {
        match key {
            UiCmd::Primary => {
                if let Some(id) = ship.filter(|id| st.ship(*id).is_some_and(|x| x.owner == me)) {
                    super::dial::run_primary(cx, id);
                }
            }
            UiCmd::ArmAttack => {
                if let Some(id) = ship {
                    super::more::arm_weapon(cx, super::more::selected_attack(cx, id));
                }
            }
            UiCmd::Cancel => {
                if cx.cs.pick.is_some() {
                    cx.cs.pick = None;
                } else if cx.preview.0.is_some() || cx.cs.detail.is_some() {
                    cx.preview.0 = None;
                    cx.cs.detail = None;
                } else {
                    cx.cs.deselect = true;
                }
            }
            _ => {}
        }
    }
    let ship = ship?;
    let own = st.ship(ship).is_some_and(|s| s.owner == me);
    cx.cs.set_view((ship, st.phase, st.round), own);
    // Prośba skryptu po wyborze statku (gdy wybór jeszcze idzie, czeka).
    if !pending_select && let Some(tab) = cx.cs.tab_request.take() {
        cx.cs.tab = tab;
        cx.cs.last_used = tab;
    }
    if !Tab::list(own).contains(&cx.cs.tab) {
        cx.cs.tab = Tab::Fly;
    }
    Some(SectionCx { ship, me, own })
}

/// Tylko gdy kliknięty punkt należy do kilku obiektów. O legalności celu
/// rozstrzyga nadal rdzeń, dopiero po wskazaniu jednego z nich.
fn target_overlap(ctx: &egui::Context, cx: &mut Ctx) {
    let cs = &mut cx.cs;
    let st = cx.s.state();
    let Some(hits) = cs.overlap_choices(st) else {
        return;
    };
    let mut selected = None;
    let th = theme::get();
    egui::Area::new(Id::new("target_overlap"))
        .anchor(
            egui::Align2::CENTER_TOP,
            vec2(0., th.size.top_bar_h + th.sp.md),
        )
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            w::panel_frame(th).show(ui, |ui| {
                ui.label(t::LOCK_OVERLAP);
                egui::ScrollArea::vertical()
                    .max_height(200.)
                    .show(ui, |ui| {
                        for &click in hits {
                            let label = t::target_label(cx.names, st, click.target);
                            if ui.add(w::button(w::Kind::Secondary, &label)).clicked() {
                                selected = Some(click);
                            }
                        }
                    });
            });
        });
    if let Some(click) = selected {
        cs.target_clicks.push(click);
        cs.target_overlap = None;
    }
}

/// Klik w obiekt na stole w trybie wyboru celu.
fn target_click(cx: &mut Ctx, click: TargetClick) {
    let target = click.target;
    let Some(pick) = cx.cs.pick else {
        return;
    };
    let s = cx.s;
    let st = s.state();
    let me = s.me();
    if !cx.cs.target_exists(st, target) {
        return;
    }
    match pick {
        Pick::Attack(attacker) | Pick::CardAttack { ship: attacker, .. } => {
            if st.unit_owner(target) == Some(me) && !rules::friendly_attack(st, attacker, target) {
                cx.cs.pick = None;
                return;
            }
            let weapon = targets::weapon(st, pick, target, cx.cs.weapon);
            if cx.propose(click.attack(attacker, weapon)) {
                cx.cs.pick = None;
            }
        }
        Pick::Action {
            ship,
            kind,
            difficulty,
        } => {
            if target == ship && kind != ActionKind::Jam {
                return;
            }
            let Some(x) = st.ship(ship) else {
                return;
            };
            let Some(action) = crate::tokens_ui::actions_for(kind, Some(target), x)
                .into_iter()
                .next()
            else {
                return;
            };
            if cx.propose(Action::PerformAction {
                ship,
                action,
                difficulty,
            }) {
                cx.cs.pick = None;
            }
        }
    }
}

/// Pasek zakładek konsoli.
/// Pasek zakładek konsoli; z prawej stan tarczy albo przycisk główny ([`super::dial`]).
fn tabs_row(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    let manual = crate::manual::active(world.resource::<Game>());
    let ruler = world
        .resource::<Game>()
        .state()
        .is_some_and(crate::measure::free_measure);
    let list: Vec<Tab> = Tab::list(sc.own || manual)
        .iter()
        .copied()
        .filter(|tab| *tab != Tab::Measure || ruler || manual)
        .collect();
    let names: Vec<&str> = list.iter().map(|t| t.name()).collect();
    ui.horizontal(|ui| {
        {
            let mut cs = world.resource_mut::<ConsoleState>();
            let mut idx = list.iter().position(|t| *t == cs.tab).unwrap_or(0);
            cs.tab = list[idx];
            let id = Id::new("ui2_console_tabs");
            let tabs = if crate::mobile::touch_ui() {
                w::full_width_tab_bar
            } else {
                w::tab_bar
            };
            if tabs(ui, id, &names, &mut idx).is_some() {
                cs.tab = list[idx];
                cs.last_used = list[idx];
            }
            if sc.own {
                for (i, tab) in list.iter().enumerate() {
                    let target = match tab {
                        Tab::Fly => Target::Fly,
                        Tab::Attack => Target::AttackTab,
                        Tab::Tokens => Target::Tokens,
                        _ => continue,
                    };
                    if let Some(response) = ui.ctx().read_response(id.with(i)) {
                        mark(ui, target, response.rect);
                    }
                }
            }
        }
        if crate::mobile::touch_ui() {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = theme::get().sp.sm;
            if manual {
                w::muted(ui, "Manual");
            } else {
                with_ctx(world, |cx| super::dial::status_and_primary(ui, cx, sc));
            }
        });
    });
}

/// Treść bieżącej zakładki: pierwsza widoczna sekcja z lewej, reszta w prawej kolumnie.
fn tab_body(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    let tab = world.resource::<ConsoleState>().tab;
    if tab != Tab::Measure && crate::manual::active(world.resource::<Game>()) {
        manual::body(world, ui, sc.ship, tab);
        return;
    }
    let mut sections: Vec<Section> = world
        .resource::<ConsoleSections>()
        .for_tab(tab)
        .into_iter()
        .filter(|s| (s.visible)(world, sc))
        .collect();
    if crate::mobile::touch_ui() {
        if tab == Tab::Fly {
            sections.sort_by_key(|s| s.id == "dial");
        }
        for s in &sections {
            ui.push_id(s.id, |ui| (s.ui)(world, ui, sc));
        }
        return;
    }
    let Some((first, rest)) = sections.split_first() else {
        return;
    };
    let th = theme::get();
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.lg;
        ui.vertical(|ui| {
            ui.set_max_height(h);
            (first.ui)(world, ui, sc);
        });
        if rest.is_empty() {
            return;
        }
        w::divider_v(ui, h);
        let rest_w = ui.available_width();
        egui::ScrollArea::vertical()
            .id_salt(("ui2_console_right", tab))
            .max_height(h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(rest_w);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = th.sp.sm;
                    for s in rest {
                        (s.ui)(world, ui, sc);
                    }
                });
            });
    });
}

// --- Tożsamość --------------------------------------------------------------------------------

/// Kadłub, tarcze, ładunki i Moc statku (stan, maks.).
pub struct Stats {
    pub hull: (i32, i32),
    pub shields: (i32, i32),
    pub charges: (i32, i32),
    pub force: (i32, i32),
}

/// Liczniki statku z karty albo z katalogu statków testowych.
pub fn stats(ship: &StateShip) -> Stats {
    let (hull, shields, charges, force) = match &ship.card {
        Some(c) => (c.hull, c.shields, c.charges, c.force),
        None => testships::by_name(&ship.name).map_or(
            (
                ship.counter(Counter::Hull),
                ship.counter(Counter::Shields),
                0,
                0,
            ),
            |s| (s.hull, s.shields, 0, 0),
        ),
    };
    let v = |c: Counter| i32::from(ship.counter(c));
    Stats {
        hull: (v(Counter::Hull), i32::from(hull)),
        shields: (v(Counter::Shields), i32::from(shields)),
        charges: (v(Counter::Charges), i32::from(charges)),
        force: (v(Counter::Force), i32::from(force)),
    }
}

/// Żetony statku do pokazania symbolami: symbol, liczba, nazwa.
pub fn token_syms(id: ObjectId, st: &GameState, names: &t::PlayerNames) -> Vec<(Sym, u16, String)> {
    player_tokens(id, st, names, None)
}

/// Only the owning player's session may supply a hidden dial to local UI.
pub(crate) fn private_maneuver(s: &Session, st: &GameState, id: ObjectId) -> Option<Maneuver> {
    let dial = st.dials.get(&id)?;
    if st.game_id != s.state().game_id
        || dial.owner != s.me()
        || st.ship(id)?.owner != s.me()
        || dial.revealed.is_some()
        || dial.executed
    {
        return None;
    }
    Some(s.secrets().dials.get(&dial.commit)?.maneuver)
}

pub(crate) fn player_tokens(
    id: ObjectId,
    st: &GameState,
    names: &t::PlayerNames,
    session: Option<&Session>,
) -> Vec<(Sym, u16, String)> {
    let tokens = crate::tokens_ui::chips(st, id).into_iter().map(|chip| {
        let sym = chip.token.as_ref().map_or(Sym::TokenLocked, Sym::token);
        (sym, chip.count, chip.tip(names, st, id))
    });
    let movement = session
        .and_then(|s| private_maneuver(s, st, id))
        .or_else(|| {
            st.abilities
                .moments
                .iter()
                .rev()
                .find(|e| e.subject == id && e.ev == icewing_core::ability::Ev::ManeuverExecuted)
                .and_then(|e| e.maneuver.map(|run| run.maneuver))
        })
        .or_else(|| st.dials.get(&id).and_then(|d| d.revealed.or(d.shown)))
        .map(|m| {
            let sym = Sym::maneuver(&m);
            let (glyph, alt) = sym.glyph();
            let symbol = crate::ship_moves::dial_entries(st, id)
                .and_then(|entries| entries.into_iter().find(|(mv, _)| *mv == m))
                .map_or(sym, |(_, d)| Sym::Dial(glyph, alt, d));
            (symbol, u16::from(m.speed), t::maneuver_name(&m))
        });
    movement
        .into_iter()
        .chain(
            crate::tokens_ui::mission_marker(st, id)
                .into_iter()
                .map(|(sym, label)| (sym, 1, label)),
        )
        .chain(tokens)
        .collect()
}

/// Wartości z karty. Modyfikatory konkretnego strzału uwzględnia dopiero rzut.
fn combat_stat(ui: &mut Ui, sym: Sym, value: u8) {
    let th = theme::of(ui);
    let color = if sym == Sym::Agility {
        th.col.success
    } else {
        th.col.danger
    };
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, 40.0), egui::Sense::hover());
    w::paint_sym(
        ui.painter(),
        egui::Rect::from_min_size(rect.min, vec2(26.0, 26.0)),
        sym,
        color,
    );
    ui.painter().text(
        rect.center_bottom(),
        egui::Align2::CENTER_BOTTOM,
        value,
        th.body_strong(),
        color,
    );
}

fn combat_stats(ui: &mut Ui, ship: &StateShip) {
    let Some(card) = &ship.card else { return };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        for attack in &card.attacks {
            if let Some(arc) = rules::ArcKind::parse(&attack.arc) {
                combat_stat(ui, Sym::Arc(arc), attack.value);
            }
        }
        combat_stat(ui, Sym::Agility, card.agility);
    });
}

fn stats_scroll(ship: ObjectId, height: f32) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .id_salt(("console_stats", ship))
        .max_height(height)
        .auto_shrink([false, false])
}

fn identity_panel(world: &mut World, ui: &mut Ui, sc: &SectionCx) {
    if crate::manual::active(world.resource::<Game>()) {
        manual::identity(world, ui, sc.ship);
    } else {
        with_ctx(world, |cx| identity(ui, cx, sc));
    }
}

fn identity(ui: &mut Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let session = cx.s;
    let st = session.state();
    let Some(ship) = st.ship(sc.ship) else {
        return;
    };
    ui.spacing_mut().item_spacing.y = th.sp.xs;
    // Domyślna wysokość przycisków zostawiałaby puste miejsce pod każdym rzędem statystyk.
    ui.spacing_mut().interact_size.y = 20.0;
    let player = ship.owner.index() + 1;
    for src in st.devices.adjustments(sc.ship) {
        if let Some(spec) = rules::ability::program(st, ship, src.card)
            .and_then(|p| p.abilities.get(usize::from(src.ability)))
        {
            ui.colored_label(th.col.warning, &spec.label);
        }
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.sm;
        let initiative = icewing_core::rules::initiative(st, sc.ship);
        w::ship_badge(ui, initiative, player, 36.0).on_hover_text(t::initiative_tip(initiative));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let wmax = ui.available_width();
            let g = w::fit_name(
                ui.painter(),
                &ship.name,
                th.body_strong(),
                th.col.text,
                wmax,
            );
            let (r, _) = ui.allocate_exact_size(g.size(), egui::Sense::hover());
            ui.painter().galley(r.min, g, th.col.text);
            let kind = ship
                .card
                .as_ref()
                .map_or(t::TEST_SHIP.to_string(), |c| c.ship.name.clone());
            ui.label(
                RichText::new(kind)
                    .font(th.small())
                    .color(th.col.text_muted),
            );
        });
    });
    ui.add_space(2.0);
    combat_stats(ui, ship);
    let s = stats(ship);
    let width = ui.available_width();
    let groups = [
        (Unit::Hull, s.hull.0, s.hull.1),
        (Unit::Shield, s.shields.0, s.shields.1),
    ];
    let resp = w::units_bar_flash(
        ui,
        Some(Id::new(("ui2_console_units", sc.ship))),
        &groups,
        width,
        th.size.unit,
    );
    resp.on_hover_text(format!(
        "Hull {}/{} · Shields {}/{}",
        s.hull.0, s.hull.1, s.shields.0, s.shields.1
    ));
    if s.force.1 > 0 || s.charges.1 > 0 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.md;
            for (c, unit, v) in [
                (Counter::Force, Unit::Force, s.force),
                (Counter::Charges, Unit::Charge, s.charges),
            ] {
                if v.1 > 0 {
                    let r = w::unit_pips_flash(
                        ui,
                        Some(Id::new(("ui2_console_pips", sc.ship))),
                        unit,
                        v.1,
                        v.0,
                    );
                    r.on_hover_text(format!("{} {}/{}", t::counter_name(c), v.0, v.1));
                }
            }
        });
    }
    status_tokens(ui, sc.ship, st, cx.names, Some(session));
}

/// Żetony do odczytu.
fn status_tokens(
    ui: &mut Ui,
    id: ObjectId,
    st: &GameState,
    names: &t::PlayerNames,
    session: Option<&Session>,
) {
    let Some(ship) = st.ship(id) else { return };
    let toks = player_tokens(id, st, names, session);
    if !toks.is_empty() || !ship.damage.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for (sym, n, name) in toks {
                token_glyph(ui, sym, n, &name, 22.0);
            }
            if !ship.damage.is_empty() {
                let up = ship.damage.iter().filter(|c| c.faceup).count();
                for (sym, count) in [(Sym::Hit, ship.damage.len() - up), (Sym::TokenCrit, up)] {
                    if count > 0 {
                        let kind = if sym == Sym::Hit {
                            "Damage"
                        } else {
                            "Critical damage"
                        };
                        token_icon(ui, sym, count as u16, 22.0).on_hover_text(format!(
                            "{kind}\n{} · {}",
                            names.get(ship.owner),
                            t::ship_label(st, id)
                        ));
                    }
                }
            }
        });
    }
}

/// Żeton do odczytu: glif w kolorze rodzaju, liczba przy więcej niż jednym, nazwa po najechaniu.
pub fn token_glyph(ui: &mut Ui, sym: Sym, n: u16, name: &str, side: f32) -> egui::Response {
    token_icon(ui, sym, n, side).on_hover_text(name)
}

pub(super) fn token_icon(ui: &mut Ui, sym: Sym, n: u16, side: f32) -> egui::Response {
    let th = theme::of(ui);
    let count = (n > 1 || sym.is_maneuver()).then(|| {
        ui.painter()
            .layout_no_wrap(n.to_string(), th.font_strong(10.), th.col.text)
    });
    let extra = count.as_ref().map_or(0., |g| g.size().x + 2.);
    let (rect, resp) = ui.allocate_exact_size(vec2(side + extra, side), egui::Sense::hover());
    let r = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(side));
    w::paint_sym(ui.painter(), r, sym, w::token_color(th, sym));
    if let Some(g) = count {
        ui.painter().galley(rect.max - g.size(), g, th.col.text);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_choice_blocks_commands_from_the_panels_behind_it() {
        let mut app = App::new();
        app.insert_resource(ConsoleState {
            scenario: Some((icewing_core::GameId([2; 16]), 2, 1)),
            ..Default::default()
        })
        .insert_resource(GameInbox(vec![
            GameCmd::Propose(Action::SkipAction { ship: 1 }),
            GameCmd::Propose(Action::Undo),
            GameCmd::Propose(Action::Chat { text: "ok".into() }),
        ]))
        .add_systems(Update, guard_scenario);
        app.update();
        assert!(matches!(
            app.world().resource::<GameInbox>().0.as_slice(),
            [GameCmd::Propose(Action::Chat { .. })]
        ));
        app.world_mut().resource_mut::<ConsoleState>().scenario = None;
        app.world_mut()
            .resource_mut::<GameInbox>()
            .0
            .push(GameCmd::Propose(Action::Scramble {
                ship: 1,
                satellite: 0,
            }));
        app.update();
        assert_eq!(app.world().resource::<GameInbox>().0.len(), 2);
    }

    #[test]
    fn bombs_cannot_be_locked_and_clicks_reach_covered_tokens() {
        use icewing_core::geometry::{Pose, Vec2 as PointMm, device::DeviceKind};
        use icewing_core::rules::devices::{Device, DeviceChoice};
        let mut st = GameState::new(icewing_core::GameId([0; 16]));
        st.devices.tokens.push(Device {
            id: 3,
            owner: PlayerId::Host,
            ship: 1,
            kind: DeviceKind::SeismicCharge,
            pose: Pose::default(),
            damage: 0,
            charges: 0,
            engaged: false,
            fuses: 0,
        });
        st.obstacles.tokens.push(rules::obstacle::Token {
            id: 10_001,
            owner: PlayerId::Guest,
            placed_by: Some(PlayerId::Host.into()),
            pose: Some(Pose::default()),
            xws: "coreasteroid0".into(),
        });
        let p = PointMm::new(0., 0.);
        let mut cs = ConsoleState {
            pick: Some(Pick::Attack(1)),
            ..Default::default()
        };
        assert_eq!(cs.point_targets(&st, p, Some(2)), [2]);
        assert!(!cs.target_exists(&st, 3));
        cs.pick = Some(Pick::Action {
            ship: 1,
            kind: ActionKind::Lock,
            difficulty: Difficulty::White,
        });
        let hits = cs.point_targets(&st, p, Some(2));
        assert_eq!(hits, [2, 10_001]);
        cs.point_click(&st, hits, false);
        assert!(cs.overlap_choices(&st).is_some());
        assert!(cs.target_clicks.is_empty());
        assert!(!cs.target_exists(&st, 3));
        assert_eq!(
            t::lock_on(&t::PlayerNames::default(), &st, 3),
            "Lock on Host · Seismic Charge #3"
        );
        let mut names = t::PlayerNames::default();
        names.set(PlayerId::Host, "Aurora");
        names.set(PlayerId::Guest, "Nowa");
        assert_eq!(
            t::lock_on(&names, &st, 3),
            "Lock on Aurora · Seismic Charge #3"
        );
        // Przeszkodę wystawiła Aurora, ale należy do Nowej.
        assert_eq!(t::target_label(&names, &st, 10_001), "Nowa · Core 0");
        st.devices.choice = Some(DeviceChoice {
            prompt: rules::devices::DevicePrompt::Seismic(3),
            owner: PlayerId::Host,
            targets: vec![10_001],
        });
        cs.pick = None;
        cs.ability.active = true;
        let hits = cs.point_targets(&st, p, Some(2));
        assert_eq!(hits, [10_001]);
        cs.point_click(&st, hits, false);
        assert_eq!(cs.target_clicks[0].target, 10_001);
        assert!(cs.overlap_choices(&st).is_none());
        assert!(!cs.target_exists(&st, 3));
        assert!(cs.target_exists(&st, 10_001));
        st.devices.tokens.push(Device {
            id: 4,
            kind: DeviceKind::LooseCargo,
            ..st.devices.tokens[0]
        });
        assert!(cs.target_exists(&st, 4));
        let hits = cs.point_targets(&st, p, Some(2));
        assert_eq!(hits, [4, 10_001]);
        cs.point_click(&st, hits, false);
        assert!(cs.overlap_choices(&st).is_some());
        assert!(crate::measure::auto_overlay(&st, &cs).is_none());
    }

    #[test]
    fn covered_probe_can_be_attacked_with_shift_or_locked() {
        use icewing_core::geometry::{Pose, Vec2 as PointMm, device::DeviceKind};
        use icewing_core::rules::devices::Device;
        let mut st = GameState::new(icewing_core::GameId([0; 16]));
        let probe = Device {
            id: 3,
            owner: PlayerId::Guest,
            ship: 2,
            kind: DeviceKind::Drk1,
            pose: Pose::default(),
            damage: 0,
            charges: 0,
            engaged: false,
            fuses: 0,
        };
        st.devices.tokens.extend([
            probe,
            Device {
                id: 4,
                kind: DeviceKind::SeismicCharge,
                ..probe
            },
        ]);
        let p = PointMm::new(0., 0.);
        let mut cs = ConsoleState {
            pick: Some(Pick::Attack(1)),
            ..Default::default()
        };
        assert_eq!(cs.point_targets(&st, p, None), [3]);
        let hits = cs.point_targets(&st, p, Some(2));
        assert_eq!(hits, [2, 3]);
        cs.point_click(&st, hits, true);
        assert!(cs.target_clicks.is_empty());
        let choices = cs.overlap_choices(&st).unwrap();
        assert_eq!(choices.len(), 2);
        let weapon = Weapon::Primary { arc: 0 };
        assert_eq!(
            choices[1].attack(1, weapon),
            Action::EngageObstructed {
                ship: 1,
                target: 3,
                weapon,
            }
        );
        cs.pick = Some(Pick::Action {
            ship: 1,
            kind: ActionKind::Lock,
            difficulty: Difficulty::White,
        });
        assert!(cs.overlap_choices(&st).is_none());
        let hits = cs.point_targets(&st, p, Some(2));
        assert_eq!(hits, [2, 3]);
        cs.point_click(&st, hits, false);
        let choices = cs.overlap_choices(&st).unwrap();
        assert_eq!(choices[1].target, 3);
        assert!(!choices[1].shift);
        icewing_core::apply(
            &mut st,
            PlayerId::Guest,
            &Action::Chat {
                text: "Good luck!".into(),
            },
        )
        .unwrap();
        assert_eq!(cs.overlap_choices(&st).unwrap().len(), 2);
        st.seq += 1;
        assert!(cs.overlap_choices(&st).is_none());
    }

    #[test]
    fn shift_click_changes_only_the_attack_line_preference() {
        let weapon = Weapon::Primary { arc: 1 };
        let click = TargetClick {
            target: 3,
            shift: false,
        };
        assert_eq!(
            click.attack(2, weapon),
            Action::Engage {
                ship: 2,
                target: 3,
                weapon
            }
        );
        assert_eq!(
            TargetClick {
                shift: true,
                ..click
            }
            .attack(2, weapon),
            Action::EngageObstructed {
                ship: 2,
                target: 3,
                weapon
            }
        );
    }

    #[test]
    fn maneuver_preview_uses_public_dials_only() {
        let mut st = GameState::new(Default::default());
        let names = t::PlayerNames::default();
        st.dials.insert(
            1,
            icewing_core::state::Dial {
                owner: PlayerId::Guest,
                commit: [1; 32],
                revealed: None,
                executed: false,
                shown: None,
            },
        );
        assert!(token_syms(1, &st, &names).is_empty());
        st.dials.get_mut(&1).unwrap().revealed =
            Some(icewing_core::geometry::Maneuver::straight(1));
        let icons = token_syms(1, &st, &names);
        assert_eq!((icons[0].0, icons[0].1), (Sym::Straight, 1));
    }

    #[test]
    fn token_rows_scroll() {
        use icewing_core::geometry::{BaseSize, Pose};
        use icewing_core::state::{GameId, Token};
        let mut st = GameState::new(GameId([3; 16]));
        icewing_core::apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: BaseSize::Large,
                pose: Pose::new(0, 0, 0),
                name: "Test".into(),
            },
        )
        .unwrap();
        let ship = st.ships.get_mut(&1).unwrap();
        ship.card = Some(testships::test_card("Test", 3, &["Double Turret Arc"]));
        for source in 2..20 {
            let mut other = st.ships[&1].clone();
            other.owner = PlayerId::Guest;
            other.tokens.insert(Token::Lock { target: 1 }, 1);
            st.ships.insert(source, other);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let frame = |events| {
            let ship = st.ship(1).unwrap();
            let mut offset = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(IDENTITY_W - theme::get().sp.md);
                    offset = stats_scroll(1, 80.0)
                        .show(ui, |ui| {
                            combat_stats(ui, ship);
                            status_tokens(ui, 1, &st, &t::PlayerNames::default(), None);
                        })
                        .state
                        .offset
                        .y;
                },
            );
            output.textures_delta.clear();
            offset
        };
        frame(vec![]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(12., 15.))]);
        let offset = frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -60.),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(offset > 0.0);
    }

    /// Broń, kolor i szczegóły wybrane przy jednym statku nie przechodzą na inny ani na
    /// następną fazę; ten sam widok ich nie rusza.
    #[test]
    fn view_change_clears_section_choices() {
        let mut cs = ConsoleState::default();
        cs.set_view((1, Phase::Engagement, 1), true);
        cs.weapon = Some(Weapon::Card { card: 2 });
        cs.other_color = Some(Difficulty::Red);
        cs.detail = Some((1, Detail::Reload(Difficulty::Red)));
        cs.set_view((1, Phase::Engagement, 1), true);
        assert_eq!(cs.weapon, Some(Weapon::Card { card: 2 }));
        assert_eq!(cs.other_color, Some(Difficulty::Red));
        assert!(cs.detail.is_some());
        cs.set_view((2, Phase::Engagement, 1), true);
        assert_eq!(cs.weapon, None);
        assert_eq!(cs.other_color, None);
        assert_eq!(cs.detail, None);
        cs.weapon = Some(Weapon::Primary { arc: 1 });
        cs.set_view((2, Phase::End, 1), true);
        assert_eq!(cs.weapon, None);
    }

    #[test]
    fn default_tab_follows_phase_only() {
        assert_eq!(default_tab(Phase::Planning, Tab::More, true), Tab::Fly);
        assert_eq!(default_tab(Phase::Activation, Tab::More, true), Tab::Fly);
        assert_eq!(default_tab(Phase::Engagement, Tab::Fly, true), Tab::Attack);
        // Przeciwnik nie ma zakładki `Attack`.
        assert_eq!(default_tab(Phase::Engagement, Tab::Fly, false), Tab::Fly);
        assert_eq!(default_tab(Phase::End, Tab::Measure, true), Tab::Measure);
        assert_eq!(default_tab(Phase::Setup, Tab::Tokens, false), Tab::Tokens);
        assert_eq!(default_tab(Phase::System, Tab::Attack, false), Tab::Fly);
    }

    /// Faza x zdarzenie: zakładka zmienia się tylko przy wyborze statku i zmianie fazy.
    #[test]
    fn tab_changes_only_on_ship_or_phase_change() {
        let act = Some((1, Phase::Activation, 1));
        // Gracz wybrał `Measure`; zdarzenia w grze (ten sam statek, ta sama faza) nic nie
        // zmieniają, także po odsłonięciu, ruchu czy rzucie.
        for _ in 0..3 {
            assert_eq!(
                next_tab(Tab::Measure, Tab::Measure, act, act, true),
                Tab::Measure
            );
        }
        // Inny statek: domyślna dla fazy.
        let other = Some((2, Phase::Activation, 1));
        assert_eq!(
            next_tab(Tab::Measure, Tab::Measure, act, other, true),
            Tab::Fly
        );
        // Zmiana fazy: domyślna dla nowej.
        let eng = Some((1, Phase::Engagement, 1));
        assert_eq!(next_tab(Tab::Fly, Tab::Fly, act, eng, true), Tab::Attack);
        // Faza bez domyślnej: ostatnio używana.
        let end = Some((1, Phase::End, 1));
        assert_eq!(
            next_tab(Tab::Attack, Tab::Tokens, eng, end, true),
            Tab::Tokens
        );
        // Pierwszy wybór statku.
        assert_eq!(next_tab(Tab::More, Tab::More, None, eng, true), Tab::Attack);
        // Brak wyboru: bez zmian.
        assert_eq!(next_tab(Tab::More, Tab::More, eng, None, true), Tab::More);
    }

    fn noop_ui(_: &mut World, _: &mut Ui, _: &SectionCx) {}

    fn section(id: &'static str, tab: Tab, order: u16) -> Section {
        Section {
            id,
            tab,
            order,
            visible: |_, _| true,
            ui: noop_ui,
        }
    }

    #[test]
    fn sections_come_in_order() {
        let mut s = ConsoleSections::default();
        s.add(section("c", Tab::Fly, 30));
        s.add(section("a", Tab::Fly, 10));
        s.add(section("m", Tab::Measure, 5));
        s.add(section("b", Tab::Fly, 20));
        let ids: Vec<&str> = s.for_tab(Tab::Fly).iter().map(|x| x.id).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(s.for_tab(Tab::Measure).len(), 1);
        assert!(s.for_tab(Tab::More).is_empty());
    }

    #[test]
    fn higher_priority_takeover_wins() {
        let mut world = World::new();
        let mut t = ConsoleTakeovers::default();
        assert!(t.active(&world).is_none());
        let mk = |id, priority, active: fn(&World) -> bool| Takeover {
            id,
            priority,
            active,
            ui: |_, _| {},
        };
        t.add(mk("low", 1, |_| true));
        t.add(mk("high", 9, |_| true));
        t.add(mk("off", 50, |_| false));
        t.add(mk("same", 9, |_| true));
        assert_eq!(t.active(&world).map(|x| x.id), Some("high"));
        world.insert_resource(Selection::default());
        world.insert_resource(ConsoleState {
            collapsed: true,
            ..default()
        });
        assert!(!shown(&world));
        world.insert_resource(t);
        assert!(shown(&world));
        assert!(world.resource::<ConsoleState>().collapsed);
    }

    #[test]
    fn tab_names_parse() {
        for tab in Tab::ALL {
            assert_eq!(Tab::parse(tab.name()), Some(tab));
        }
        assert_eq!(Tab::parse(" attack "), Some(Tab::Attack));
        assert_eq!(Tab::parse("Dice"), None);
    }
}
