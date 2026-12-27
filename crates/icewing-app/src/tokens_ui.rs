//! Żetony i akcje statku w interfejsie (krok 12a): krążki przy bazie statku na stole, ikony
//! żetonów pod kartą pilota w panelu statku, zakładka `Tokens` konsoli statku (UI.4) oraz
//! okno obowiązkowego wyboru po zagłuszeniu. Logika paska akcji (co pokazać, jaka akcja
//! rdzenia) to czyste funkcje na górze pliku; pasek akcji rysuje konsola (`ui2::action_bar`).
//! Program niczego nie proponuje ani nie wyszarza: zasady odpowiadają po kliknięciu.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use icewing_core::action::{Action, ShipAction};
use icewing_core::geometry::ObjectId;
use icewing_core::rules::{self, TokenColor, TokenShape};

use icewing_core::state::{
    ActionKind, ChoiceKind, GameState, PendingKind, Ship as StateShip, Token,
};

use crate::game::{Game, GameCmd, GameInbox};
use crate::media::add_mipmaps;
use crate::pack::Pack;
use crate::table::Ship;
use crate::text as t;
use crate::ui2::console::{self, ConsoleExt, Ctx, Section, SectionCx, Tab};
use crate::ui2::icons::Sym;
use crate::ui2::theme;
use crate::ui2::widgets as w;

pub struct TokensUiPlugin;

impl Plugin for TokensUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, disc_assets)
            .add_systems(Update, sync_discs)
            .add_systems(EguiPrimaryContextPass, jam_window)
            // Zakładka `Tokens` konsoli statku (krok UI.4).
            .add_console_section(Section {
                id: "tokens",
                tab: Tab::Tokens,
                order: 10,
                visible: |_, _| true,
                ui: console_section,
            });
    }
}

// --- Logika --------------------------------------------------------------------------------

/// Wszystkie rodzaje akcji `PerformAction` w kolejności menu.
pub const ALL_KINDS: [ActionKind; 10] = [
    ActionKind::Focus,
    ActionKind::Evade,
    ActionKind::Calculate,
    ActionKind::Lock,
    ActionKind::Jam,
    ActionKind::Reinforce,
    ActionKind::Cloak,
    ActionKind::Reload,
    ActionKind::Coordinate,
    ActionKind::RotateArc,
];

/// Żetony do dodania z menu (bez namierzenia: namierzenie daje akcja `Lock`).
pub const ADDABLE: [Token; 13] = [
    Token::Focus,
    Token::Evade,
    Token::Calculate,
    Token::ReinforceFore,
    Token::ReinforceAft,
    Token::Stress,
    Token::Strain,
    Token::Deplete,
    Token::Ion,
    Token::Jam,
    Token::Tractor,
    Token::Disarm,
    Token::Cloak,
];

/// Sloty kart, które przeładowanie odnawia (jak w rdzeniu, RR RELOAD).
const RELOAD_SLOTS: [&str; 3] = ["Torpedo", "Missile", "Device"];

/// Ulepszenia, które przeładowanie może odnowić (indeks, nazwa).
pub fn reload_cards(ship: &StateShip) -> Vec<(u8, String)> {
    let Some(card) = &ship.card else {
        return Vec::new();
    };
    card.upgrades
        .iter()
        .enumerate()
        .filter(|(_, u)| RELOAD_SLOTS.contains(&u.slot.as_str()))
        .filter_map(|(i, u)| u8::try_from(i).ok().map(|i| (i, u.card.name.clone())))
        .collect()
}

/// Akcje rdzenia dla rodzaju z menu: cel z listy wyboru (namierzenie, zagłuszenie,
/// koordynacja), obie strony wzmocnienia, przeładowanie każdej karty. Pusta lista: brak celu
/// albo karty.
pub fn actions_for(
    kind: ActionKind,
    target: Option<ObjectId>,
    ship: &StateShip,
) -> Vec<ShipAction> {
    match kind {
        ActionKind::Focus => vec![ShipAction::Focus],
        ActionKind::Evade => vec![ShipAction::Evade],
        ActionKind::Calculate => vec![ShipAction::Calculate],
        ActionKind::Cloak => vec![ShipAction::Cloak],
        ActionKind::RotateArc => icewing_core::rules::TurretFacing::ALL
            .into_iter()
            .map(ShipAction::RotateArc)
            .collect(),
        ActionKind::Reinforce => vec![
            ShipAction::Reinforce { aft: false },
            ShipAction::Reinforce { aft: true },
        ],
        ActionKind::Lock => target
            .map(|t| ShipAction::Lock { target: t })
            .into_iter()
            .collect(),
        ActionKind::Jam => target
            .map(|t| ShipAction::Jam { target: t })
            .into_iter()
            .collect(),
        ActionKind::Coordinate => target
            .map(|t| ShipAction::Coordinate { target: t })
            .into_iter()
            .collect(),
        ActionKind::Reload => reload_cards(ship)
            .into_iter()
            .map(|(card, _)| ShipAction::Reload { card })
            .collect(),
        // Krok P.13.1: akcja z karty to `UseCardAbility`, nie `PerformAction`.
        ActionKind::BarrelRoll
        | ActionKind::Boost
        | ActionKind::Slam
        | ActionKind::Scramble
        | ActionKind::Transmit
        | ActionKind::Tow
        | ActionKind::Card { .. } => Vec::new(),
    }
}

/// Skrót żetonu na ikonie i krążku.
pub fn token_abbrev(token: Token) -> String {
    match token {
        Token::Focus => "FOC".into(),
        Token::Evade => "EVD".into(),
        Token::Stress => "STR".into(),
        Token::Strain => "STN".into(),
        Token::Deplete => "DEP".into(),
        Token::Calculate => "CALC".into(),
        Token::Ion => "ION".into(),
        Token::Jam => "JAM".into(),
        Token::Tractor => "TRAC".into(),
        Token::Disarm => "DIS".into(),
        Token::Cloak => "CLK".into(),
        Token::ReinforceFore => "RF-F".into(),
        Token::ReinforceAft => "RF-A".into(),
        Token::Lock { target } => format!("LK>#{target}"),
    }
}

/// Żeton do pokazania przy statku.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub label: String,
    pub color: TokenColor,
    pub shape: TokenShape,
    pub count: u16,
    /// Żeton na statku (`Some`: da się go zdjąć `RemoveToken`); `None`: czerwona połówka
    /// namierzenia innego statku.
    pub token: Option<Token>,
}

/// Żetony statku oraz namierzenia na statek lub przeszkodę (czerwone, `LK<#n`).
pub fn chips(state: &GameState, id: ObjectId) -> Vec<Chip> {
    let mut out: Vec<Chip> = state
        .ship(id)
        .into_iter()
        .flat_map(|ship| &ship.tokens)
        .map(|(tok, n)| Chip {
            label: token_abbrev(*tok),
            color: rules::token_color(*tok),
            shape: rules::token_shape(*tok),
            count: *n,
            token: Some(*tok),
        })
        .collect();
    for (&other, s) in &state.ships {
        let n = s.token_count(Token::Lock { target: id });
        if n > 0 {
            out.push(Chip {
                label: format!("LK<#{other}"),
                color: TokenColor::Red,
                shape: TokenShape::Square,
                count: n,
                token: None,
            });
        }
    }
    out
}

/// Żetony, które zagłuszający może zdjąć statkowi (zielone i namierzenia statku).
pub fn jam_options(ship: &StateShip) -> Vec<Token> {
    // Zdobycie kolejnego zielonego żetonu może zużyć ostatnie zagłuszenie
    // przed rozstrzygnięciem wyboru. Wtedy reducer przyjmuje wyłącznie None.
    if !rules::jammed(ship) {
        return Vec::new();
    }
    ship.tokens
        .keys()
        .copied()
        .filter(|t| rules::jammable(*t))
        .collect()
}

fn token_rgb(c: TokenColor) -> [u8; 3] {
    match c {
        TokenColor::Green => [70, 185, 85],
        TokenColor::Orange => [240, 145, 40],
        TokenColor::Red => [215, 55, 50],
        TokenColor::Blue => [70, 125, 230],
    }
}

fn egui_token(c: TokenColor) -> egui::Color32 {
    let [r, g, b] = token_rgb(c);
    egui::Color32::from_rgb(r, g, b)
}

// --- Konsola statku: zakładka Tokens (krok UI.4) ------------------------------------------

/// Zakładka `Tokens` konsoli: żetony statku symbolami (klik = zdejmij jeden), namierzenia
/// innych statków na niego (do odczytu) i rząd żetonów do dodania (klik = dodaj). Żetony
/// zmienia każdy gracz (np. jon z broni przeciwnika), zasady decydują po kliknięciu.
fn console_section(world: &mut World, ui: &mut egui::Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| console_tokens(ui, cx, sc));
}

fn console_tokens(ui: &mut egui::Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    let s = cx.s;
    let st = s.state();
    let Some(ship) = st.ship(id) else {
        return;
    };
    ui.spacing_mut().item_spacing.y = th.sp.xs;
    ui.label(w::caption_text(ui, t::TOKENS_ON_SHIP));
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(th.sp.sm, th.sp.xs);
        for (tok, n) in &ship.tokens {
            let sym = Sym::token(tok);
            let name = match tok {
                Token::Lock { target } => t::lock_on(st, *target),
                other => t::token_name(other),
            };
            let tip = t::remove_token_tip(&name);
            let r = w::token_button(
                egui::Id::new(("ui2_tok", id, format!("{tok:?}"))),
                sym,
                w::token_color(th, sym),
                &tip,
            )
            .count(u8::try_from(*n).unwrap_or(u8::MAX))
            .side(30.0)
            .show(ui);
            if r.clicked() {
                remove = Some(*tok);
            }
        }
        for (&other, x) in &st.ships {
            let n = x.token_count(Token::Lock { target: id });
            if n > 0 {
                super_glyph(ui, n, &t::locked_by(st, other));
            }
        }
        if ship.tokens.is_empty()
            && !st
                .ships
                .values()
                .any(|x| x.token_count(Token::Lock { target: id }) > 0)
        {
            w::muted(ui, t::NO_TOKENS);
        }
    });
    if let Some(token) = remove {
        cx.propose(Action::RemoveToken { ship: id, token });
    }
    ui.add_space(th.sp.xs);
    ui.label(w::caption_text(ui, t::ADD_TOKEN));
    let mut add = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(th.sp.xs, th.sp.xs);
        for token in ADDABLE {
            let sym = Sym::token(&token);
            let name = t::token_name(&token);
            if w::token_button(
                egui::Id::new(("ui2_add_tok", id, format!("{token:?}"))),
                sym,
                w::token_color(th, sym),
                &name,
            )
            .side(26.0)
            .show(ui)
            .clicked()
            {
                add = Some(token);
            }
        }
    });
    if let Some(token) = add {
        cx.propose(Action::AddToken { ship: id, token });
    }
}

/// Namierzenie innego statku na ten (czerwona połówka, do odczytu).
fn super_glyph(ui: &mut egui::Ui, n: u16, name: &str) {
    crate::ui2::console::token_glyph(ui, Sym::TokenLock, n, name, 30.0);
}

// --- Okno wyboru po zagłuszeniu --------------------------------------------------------------

fn jam_window(mut contexts: EguiContexts, game: Res<Game>, mut inbox: ResMut<GameInbox>) -> Result {
    let Some(s) = game.session.as_ref() else {
        return Ok(());
    };
    let st = s.state();
    let me = s.me();
    let jam = PendingKind::Choice {
        choice: ChoiceKind::Jam,
    };
    let Some(p) = st.pending.iter().find(|p| p.owner == me && p.kind == jam) else {
        return Ok(());
    };
    let Some(ship) = st.ship(p.ship) else {
        return Ok(());
    };
    let id = p.ship;
    let ctx = contexts.ctx_mut()?;
    let mut out = Vec::new();
    egui::Window::new(t::JAM_TITLE)
        .id(egui::Id::new("jam_choice"))
        .anchor(egui::Align2::CENTER_TOP, [0.0, 70.0])
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(t::jam_prompt(&t::ship_label(st, id)));
            ui.horizontal_wrapped(|ui| {
                let options = jam_options(ship);
                if options.is_empty() {
                    if ui.button(t::JAM_NOTHING).clicked() {
                        out.push(GameCmd::Propose(Action::ResolveJam {
                            ship: id,
                            token: None,
                        }));
                    }
                    return;
                }
                for token in options {
                    let text = egui::RichText::new(t::token_label(st, &token))
                        .color(egui_token(rules::token_color(token)));
                    if ui.button(text).clicked() {
                        out.push(GameCmd::Propose(Action::ResolveJam {
                            ship: id,
                            token: Some(token),
                        }));
                    }
                }
            });
        });
    inbox.0.extend(out);
    Ok(())
}

// --- Krążki przy bazie ----------------------------------------------------------------------

/// Siatki i materiały krążków (wspólne dla wszystkich statków).
#[derive(Resource)]
struct DiscAssets {
    /// Bryły (bok i spód) w kolorze rodzaju żetonu.
    round: Handle<Mesh>,
    square: Handle<Mesh>,
    /// Płaskie wierzchy z grafiką (leżą tuż nad bryłą, zwrócone w górę).
    round_top: Handle<Mesh>,
    square_top: Handle<Mesh>,
    materials: [Handle<StandardMaterial>; 4],
}

/// Materiał wierzchu żetonu z grafiki paczki; mipmapy dochodzą po wczytaniu obrazu.
struct TopTexture {
    path: &'static str,
    material: Handle<StandardMaterial>,
    image: Handle<Image>,
    mipped: bool,
}

/// Wygląd stosu krążków: żeton (`None`: czerwona połówka cudzego namierzenia), kolor,
/// kształt, liczba.
type Stack = (Option<Token>, TokenColor, TokenShape, u16);

/// Krążki statku i ich opis (przebudowa tylko po zmianie).
#[derive(Component, Default)]
struct TokenDiscs {
    sig: Vec<Stack>,
    discs: Vec<Entity>,
}

/// Grafika żetonu w paczce (`media\tokens`, jak w modzie); bez paczki krążek ma sam kolor.
fn texture_path(token: Option<Token>) -> &'static str {
    match token {
        Some(Token::Focus) => "media/tokens/round/focus.jpg",
        Some(Token::Evade) => "media/tokens/round/evade.jpg",
        Some(Token::Calculate) => "media/tokens/round/calculate.jpg",
        Some(Token::ReinforceFore | Token::ReinforceAft) => "media/tokens/round/reinforce.jpg",
        Some(Token::Jam) => "media/tokens/round/jam.jpg",
        Some(Token::Tractor) => "media/tokens/round/tractor.jpg",
        Some(Token::Disarm) => "media/tokens/round/disarm.jpg",
        Some(Token::Stress) => "media/tokens/squared/stress.jpg",
        Some(Token::Strain) => "media/tokens/squared/Strain.jpg",
        Some(Token::Deplete) => "media/tokens/squared/deplete.jpg",
        Some(Token::Ion) => "media/tokens/squared/ion.jpg",
        Some(Token::Cloak) => "media/tokens/squared/cloak.jpg",
        Some(Token::Lock { .. }) | None => "media/tokens/squared/TL.png",
    }
}

/// Grubość jednego krążka (mm) i najwięcej krążków w stosie.
const DISC_H: f32 = 1.6;
const MAX_STACK: u16 = 5;
/// Krok między stosami wzdłuż boku bazy (mm).
const DISC_STEP: f32 = 20.0;
/// Średnica okrągłego żetonu i bok kwadratowego (mm).
const ROUND_D: f32 = 19.0;
const SQUARE_SIDE: f32 = 17.0;
/// Wierzch leży tyle nad bryłą (mm), bez z-fightingu.
const TOP_LIFT: f32 = 0.05;

fn color_index(c: TokenColor) -> usize {
    match c {
        TokenColor::Green => 0,
        TokenColor::Orange => 1,
        TokenColor::Red => 2,
        TokenColor::Blue => 3,
    }
}

fn disc_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut mat = |c: TokenColor| {
        let [r, g, b] = token_rgb(c);
        materials.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            perceptual_roughness: 0.5,
            ..default()
        })
    };
    let materials = [
        mat(TokenColor::Green),
        mat(TokenColor::Orange),
        mat(TokenColor::Red),
        mat(TokenColor::Blue),
    ];
    commands.insert_resource(DiscAssets {
        round: meshes.add(Cylinder::new(ROUND_D / 2.0, DISC_H)),
        square: meshes.add(Cuboid::new(SQUARE_SIDE, DISC_H, SQUARE_SIDE)),
        round_top: meshes.add(Circle::new(ROUND_D / 2.0 - 0.1).mesh().resolution(48)),
        square_top: meshes.add(Rectangle::new(SQUARE_SIDE - 0.2, SQUARE_SIDE - 0.2)),
        materials,
    });
}

/// Położenie `i`-tego stosu przy bazie o boku `base_mm` (lokalnie względem statku): wzdłuż
/// prawego boku od przodu, potem wzdłuż lewego.
fn stack_offset(i: usize, base_mm: f32) -> Vec2 {
    let per_side = ((base_mm / DISC_STEP).floor() as usize).max(1);
    let side = if (i / per_side).is_multiple_of(2) {
        1.0
    } else {
        -1.0
    };
    // Po zapełnieniu obu boków kolejna kolumna dalej od bazy.
    let column = (i / (2 * per_side)) as f32;
    let row = (i % per_side) as f32;
    let x = side * (base_mm / 2.0 + DISC_STEP / 2.0 + 1.0 + column * DISC_STEP);
    let z = -base_mm / 2.0 + DISC_STEP / 2.0 + row * DISC_STEP;
    Vec2::new(x, z)
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn sync_discs(
    mut commands: Commands,
    game: Res<Game>,
    assets: Option<Res<DiscAssets>>,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut textured: Local<Vec<TopTexture>>,
    ships: Query<(Entity, &Ship)>,
    obstacles: Query<(Entity, &crate::measure::obstacles::Placed)>,
    devices: Query<(Entity, &crate::measure::devices::Placed)>,
    mut layouts: Query<&mut TokenDiscs>,
) {
    // Mipmapy po wczytaniu obrazu (asynchronicznie), tą samą funkcją co tekstury statków.
    for t in textured.iter_mut().filter(|t| !t.mipped) {
        if let Some(mut img) = images.get_mut(&t.image) {
            add_mipmaps(&mut img);
            t.mipped = true;
        }
    }
    let (Some(state), Some(assets)) = (game.state(), assets) else {
        return;
    };
    let objects = ships
        .iter()
        .filter_map(|(e, ship)| Some((e, ship.game?, ship.base_mm)))
        .chain(obstacles.iter().map(|(e, t)| (e, t.id, 60.)))
        .chain(devices.iter().map(|(e, t)| (e, t.id, t.width)));
    for (entity, id, base_mm) in objects {
        let sig: Vec<Stack> = chips(state, id)
            .iter()
            .map(|c| (c.token, c.color, c.shape, c.count))
            .collect();
        let old = match layouts.get_mut(entity) {
            Ok(mut d) => {
                if d.sig == sig {
                    continue;
                }
                std::mem::take(&mut d.discs)
            }
            Err(_) if sig.is_empty() => continue,
            Err(_) => Vec::new(),
        };
        for e in old {
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.try_despawn();
            }
        }
        let mut spawned = Vec::new();
        for (i, (token, color, shape, count)) in sig.iter().enumerate() {
            let at = stack_offset(i, base_mm);
            let mesh = match shape {
                TokenShape::Circular => assets.round.clone(),
                TokenShape::Square => assets.square.clone(),
            };
            // Wierzch z grafiki paczki (jeden materiał na plik); bez paczki sam kolor bryły.
            let path = texture_path(*token);
            let top = match textured.iter().find(|t| t.path == path) {
                Some(t) => Some(t.material.clone()),
                None if pack.file_exists(path) => {
                    let image = server.load(path);
                    let m = materials.add(StandardMaterial {
                        base_color_texture: Some(image.clone()),
                        unlit: true,
                        ..default()
                    });
                    textured.push(TopTexture {
                        path,
                        material: m.clone(),
                        image,
                        mipped: false,
                    });
                    Some(m)
                }
                None => None,
            };
            let top_mesh = match shape {
                TokenShape::Circular => assets.round_top.clone(),
                TokenShape::Square => assets.square_top.clone(),
            };
            let side = assets.materials[color_index(*color)].clone();
            for k in 0..(*count).min(MAX_STACK) {
                let y = DISC_H / 2.0 + f32::from(k) * (DISC_H + 0.3);
                let e = commands
                    .spawn((
                        Name::new("Żeton"),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(side.clone()),
                        Transform::from_xyz(at.x, y, at.y),
                        ChildOf(entity),
                    ))
                    .id();
                if let Some(top) = &top {
                    commands.spawn((
                        Name::new("Wierzch żetonu"),
                        Mesh3d(top_mesh.clone()),
                        MeshMaterial3d(top.clone()),
                        Transform::from_xyz(0.0, DISC_H / 2.0 + TOP_LIFT, 0.0)
                            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                        ChildOf(e),
                    ));
                }
                spawned.push(e);
            }
        }
        commands.entity(entity).insert(TokenDiscs {
            sig,
            discs: spawned,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::state::{GameId, PlayerId};

    fn ship(owner: PlayerId) -> StateShip {
        StateShip {
            owner,
            name: "t".into(),
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            counters: Default::default(),
            tokens: Default::default(),
            card: None,
            flipped: Default::default(),
            activated: false,
            engaged: false,
            turret: Default::default(),
            actions: Default::default(),
            ion_maneuver: false,
            damage: Vec::new(),
            card_state: Default::default(),
            conditions: Vec::new(),
            attacks_round: Vec::new(),
        }
    }

    #[test]
    fn chips_show_tokens_and_red_lock_halves() {
        let mut st = GameState::new(GameId([0; 16]));
        let mut a = ship(PlayerId::Host);
        a.tokens.insert(Token::Focus, 2);
        a.tokens.insert(Token::Lock { target: 2 }, 1);
        let mut b = ship(PlayerId::Guest);
        b.tokens.insert(Token::Ion, 1);
        st.ships.insert(1, a);
        st.ships.insert(2, b);
        let c1 = chips(&st, 1);
        assert_eq!(c1.len(), 2);
        assert_eq!(c1[0].label, "FOC");
        assert_eq!(c1[0].count, 2);
        assert_eq!(c1[0].shape, TokenShape::Circular);
        assert_eq!(c1[1].label, "LK>#2");
        assert_eq!(c1[1].color, TokenColor::Blue);
        let c2 = chips(&st, 2);
        assert_eq!(
            c2.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
            ["ION", "LK<#1"]
        );
        assert_eq!(c2[1].token, None);
        assert_eq!(c2[1].color, TokenColor::Red);
    }

    #[test]
    fn targeting_a_placed_obstacle_is_for_locks_only() {
        use crate::ui2::console::{ConsoleState, Pick};
        use icewing_core::geometry::Vec2;
        use icewing_core::squad::Difficulty;
        let mut st = GameState::new(GameId([7; 16]));
        let target = 10_004;
        st.obstacles
            .tokens
            .push(icewing_core::rules::obstacle::Token {
                id: target,
                owner: PlayerId::Guest,
                xws: "gascloud5".into(),
                pose: None,
                placed_by: None,
            });
        let pick = |kind| Pick::Action {
            ship: 1,
            kind,
            difficulty: Difficulty::White,
        };
        let mut cs = ConsoleState::default();
        cs.pick = Some(pick(ActionKind::Lock));
        assert!(!cs.target_exists(&st, target));
        st.obstacles.tokens[0].pose = Some(Pose::new(0, 0, 55000));
        st.obstacles.tokens[0].placed_by = Some(PlayerId::Host);
        assert_eq!(
            crate::measure::obstacles::at_point(&st, Vec2::new(0., 0.))
                .unwrap()
                .id,
            target
        );
        assert!(cs.target_exists(&st, target));
        for other in [
            Pick::Attack(1),
            pick(ActionKind::Jam),
            pick(ActionKind::Coordinate),
        ] {
            cs.pick = Some(other);
            assert!(!cs.target_exists(&st, target));
        }
        let mut s = ship(PlayerId::Host);
        s.tokens.insert(Token::Lock { target }, 1);
        st.ships.insert(1, s);
        assert_eq!(t::lock_on(&st, target), "Lock on P2 · Gas 5");
        assert_eq!(chips(&st, target)[0].label, "LK<#1");
    }

    #[test]
    fn actions_need_target_or_card() {
        let s = ship(PlayerId::Host);
        assert!(actions_for(ActionKind::Lock, None, &s).is_empty());
        assert_eq!(
            actions_for(ActionKind::Jam, Some(4), &s),
            [ShipAction::Jam { target: 4 }]
        );
        assert_eq!(actions_for(ActionKind::Reinforce, None, &s).len(), 2);
        assert!(actions_for(ActionKind::Reload, None, &s).is_empty());
    }

    #[test]
    fn jam_options_are_green_tokens_and_locks() {
        let mut s = ship(PlayerId::Guest);
        for t in [
            Token::Focus,
            Token::Stress,
            Token::Tractor,
            Token::Lock { target: 1 },
        ] {
            s.tokens.insert(t, 1);
        }
        assert!(jam_options(&s).is_empty());
        s.tokens.insert(Token::Jam, 1);
        assert_eq!(jam_options(&s), [Token::Focus, Token::Lock { target: 1 }]);
    }

    #[test]
    fn stacks_go_along_the_right_side_then_left() {
        let a = stack_offset(0, 40.0);
        let b = stack_offset(1, 40.0);
        let c = stack_offset(3, 40.0);
        let d = stack_offset(4, 40.0);
        assert!(a.x > 20.0 && b.x > 20.0 && c.x < -20.0);
        assert!(b.y > a.y);
        // Oba boki pełne: następna kolumna dalej od bazy, bez nakładania.
        assert!(d.x > a.x && d.y == a.y);
    }
}
