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

mod layout;
use layout::{Footprint, Placement};

/// Wspólne dla graczy i obserwatora. Samo rysowanie bez komend gracza.
pub(crate) struct TokenDiscsPlugin;

impl Plugin for TokenDiscsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TokenDiscs>()
            .add_systems(Startup, disc_assets)
            .add_systems(PostUpdate, sync_discs.before(TransformSystems::Propagate));
    }
}

pub struct TokensUiPlugin;

impl Plugin for TokensUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(TokenDiscsPlugin)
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
        ActionKind::RotateArc => icewing_core::rules::TurretFacing::for_ship(ship)
            .iter()
            .copied()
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

/// Żeton do pokazania przy statku.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chip {
    /// Statek, który ma żeton w stanie gry. Dla czerwonej połówki jest to namierzający.
    pub owner: ObjectId,
    pub color: TokenColor,
    pub shape: TokenShape,
    pub count: u16,
    /// Żeton na statku (`Some`: da się go zdjąć `RemoveToken`); `None`: czerwona połówka
    /// namierzenia innego statku.
    pub token: Option<Token>,
}

impl Chip {
    pub fn tip(&self, names: &t::PlayerNames, state: &GameState, at: ObjectId) -> String {
        t::token_tip(
            names,
            state,
            self.owner,
            self.token.unwrap_or(Token::Lock { target: at }),
        )
    }
}

/// Namierzenie w stanie należy do źródła (np. do przerzutu i Jam),
/// na stole i paskach widnieje wyłącznie przy namierzonym obiekcie.
pub fn chips(state: &GameState, id: ObjectId) -> Vec<Chip> {
    let mut out: Vec<Chip> = state
        .ship(id)
        .into_iter()
        .flat_map(|ship| &ship.tokens)
        .filter(|(tok, _)| !matches!(tok, Token::Lock { .. }))
        .map(|(tok, n)| Chip {
            owner: id,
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
                owner: other,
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

/// Wszystkie żetony i namierzenia są do odczytu. Wydanie należy do akcji lub okna efektu.
fn console_section(world: &mut World, ui: &mut egui::Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| console_tokens(ui, cx, sc));
}

fn console_tokens(ui: &mut egui::Ui, cx: &mut Ctx, sc: &SectionCx) {
    let th = theme::of(ui);
    let id = sc.ship;
    let s = cx.s;
    let st = s.state();
    let tokens = console::player_tokens(id, st, cx.names, Some(s));
    ui.spacing_mut().item_spacing.y = th.sp.xs;
    ui.label(w::caption_text(ui, t::TOKENS_ON_SHIP));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(th.sp.sm, th.sp.xs);
        if tokens.is_empty() {
            w::muted(ui, t::NO_TOKENS);
        }
        for (sym, n, tip) in tokens {
            console::token_glyph(ui, sym, n, &tip, 30.);
        }
    });
}

// --- Okno wyboru po zagłuszeniu --------------------------------------------------------------

fn jam_window(mut contexts: EguiContexts, game: Res<Game>, mut inbox: ResMut<GameInbox>) -> Result {
    if crate::manual::active(&game) {
        return Ok(());
    }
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
                    let text = egui::RichText::new(t::token_label(&game.names, st, &token))
                        .color(egui_token(rules::token_color(token)));
                    if ui
                        .button(text)
                        .on_hover_text(t::token_tip(&game.names, st, id, token))
                        .clicked()
                    {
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

/// Znaczniki misji można wydać lub zrzucić wyłącznie w ramach jej zasad.
/// Nie są żetonami statku dla Jam ani innych efektów kart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disc {
    Token(Chip),
    Knowledge,
    Supply(u8),
}

impl Disc {
    fn carried(st: &GameState, id: ObjectId) -> Option<Self> {
        st.ship(id)?;
        if st.mission.knows(id) {
            Some(Self::Knowledge)
        } else {
            st.mission.towing(id).map(Self::Supply)
        }
    }

    fn marker(self) -> Option<(Sym, String)> {
        match self {
            Self::Token(_) => None,
            Self::Knowledge => Some((Sym::Knowledge, t::ANCIENT_KNOWLEDGE.into())),
            Self::Supply(index) => Some((Sym::Supply, format!("Supply cache #{index}"))),
        }
    }

    fn top(self) -> f32 {
        match self {
            Self::Token(_) => DISC_H + TOP_LIFT,
            Self::Knowledge => 3.93,
            Self::Supply(_) => 6.85,
        }
    }
}

pub(crate) fn mission_marker(st: &GameState, id: ObjectId) -> Option<(Sym, String)> {
    Disc::carried(st, id)?.marker()
}

/// Siatki i materiały krążków (wspólne dla wszystkich statków).
#[derive(Resource)]
struct DiscAssets {
    knowledge: Handle<Mesh>,
    supply: Handle<Mesh>,
    mission: Handle<StandardMaterial>,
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
    /// Obie strony wzmocnienia mają wspólny plik, ale różne współrzędne UV.
    token: Option<Token>,
    color: TokenColor,
    material: Handle<StandardMaterial>,
    image: Handle<Image>,
    mipped: bool,
}

/// Jeden wspólny układ żetonów. Nawet ruch statku bez żetonów może zająć
/// dotychczasowe miejsce żetonu innego statku.
#[derive(Resource, Default)]
pub(crate) struct TokenDiscs {
    frame: Option<(icewing_core::GameId, u64)>,
    draft: Option<([u8; 16], u64)>,
    observer: Option<std::sync::Weak<crate::observer::Packet>>,
    ships: Vec<(ObjectId, Footprint)>,
    drawn: Vec<(Entity, Placement)>,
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

/// Grubość krążka (mm) i dotychczasowy limit egzemplarzy jednego rodzaju.
const DISC_H: f32 = 1.6;
const MAX_COPIES: u16 = 5;
/// Krok między żetonami wzdłuż boku bazy (mm).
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
    let colors = [
        mat(TokenColor::Green),
        mat(TokenColor::Orange),
        mat(TokenColor::Red),
        mat(TokenColor::Blue),
    ];
    commands.insert_resource(DiscAssets {
        knowledge: meshes.add(crate::table::models::knowledge_token()),
        supply: meshes.add(crate::table::models::supply_token()),
        mission: materials.add(StandardMaterial {
            unlit: true,
            ..default()
        }),
        round: meshes.add(Cylinder::new(ROUND_D / 2.0, DISC_H)),
        square: meshes.add(Cuboid::new(SQUARE_SIDE, DISC_H, SQUARE_SIDE)),
        round_top: meshes.add(Circle::new(ROUND_D / 2.0 - 0.1).mesh().resolution(48)),
        square_top: meshes.add(Rectangle::new(SQUARE_SIDE - 0.2, SQUARE_SIDE - 0.2)),
        materials: colors,
    });
}

fn face_material(
    image: Handle<Image>,
    token: Option<Token>,
    color: TokenColor,
) -> StandardMaterial {
    use bevy::math::Affine2;
    let mut m = StandardMaterial {
        base_color_texture: Some(image),
        unlit: true,
        ..default()
    };
    if matches!(token, None | Some(Token::Lock { .. })) {
        // Wierzch TL.glb ma środek w UV (0,41815, 0,41815). Reszta to boki.
        m.uv_transform = Affine2::from_scale(Vec2::splat(2. * 0.41815));
        m.base_color = match color {
            TokenColor::Blue => Color::srgb(0.35, 0.79, 1.),
            _ => Color::srgb(1., 0.38, 0.35),
        };
    } else if matches!(token, Some(Token::ReinforceFore | Token::ReinforceAft)) {
        // W atlasie 1024 × 1024 obie strzałki wskazują w prawo. Górna
        // krawędź krążka odpowiada przodowi podstawki, również przy obrocie.
        let center = if token == Some(Token::ReinforceFore) {
            Vec2::new(718., 324.)
        } else {
            Vec2::new(307., 725.)
        };
        // Do wewnętrznej obwódki, bez łączników modelu po skosie.
        m.uv_transform = Affine2::from_scale_angle_translation(
            Vec2::splat(444. / 1024.),
            std::f32::consts::FRAC_PI_2,
            center / 1024.,
        ) * Affine2::from_translation(Vec2::splat(-0.5));
    }
    m
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn sync_discs(
    mut commands: Commands,
    game: Res<Game>,
    assets: Res<DiscAssets>,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut textured: Local<Vec<TopTexture>>,
    ships: Query<(&Ship, &Transform)>,
    devices: Query<&crate::measure::devices::Placed>,
    mut board: ResMut<TokenDiscs>,
    mut current: Local<Vec<(ObjectId, Footprint)>>,
) {
    for t in textured.iter_mut().filter(|t| !t.mipped) {
        if let Some(mut img) = images.get_mut(&t.image) {
            add_mipmaps(&mut img);
            t.mipped = true;
        }
    }
    let Some(state) = game.state() else {
        if board.frame.take().is_some() {
            for (e, _) in board.drawn.drain(..) {
                commands.entity(e).try_despawn();
            }
            board.ships.clear();
            board.observer = None;
        }
        return;
    };
    current.clear();
    current.extend(ships.iter().filter_map(|(ship, tr)| {
        Some((
            ship.game?,
            Footprint::new(tr, Vec2::splat(ship.base_mm * 0.5)),
        ))
    }));
    current.sort_by_key(|(id, _)| *id);
    let frame = Some((state.game_id, state.seq));
    // Draft edits and discard leave the game seq unchanged. A new draft can
    // have the same revision as the previous draft at the same game position.
    let draft = game
        .session
        .as_ref()
        .and_then(|s| s.manual())
        .map(|d| (d.id(), d.revision));
    // Klatki widza celowo nie mają seq. Zrzut lub wydanie wiedzy może
    // zmienić znaczniki bez ruchu statku i bez zmiany numeru rundy.
    let same_observer = match (&board.observer, &game.observer) {
        (None, None) => true,
        (Some(old), Some(new)) => old.as_ptr() == std::sync::Arc::as_ptr(new),
        _ => false,
    };
    if same_observer && board.frame == frame && board.draft == draft && board.ships == *current {
        return;
    }
    board.observer = game.observer.as_ref().map(std::sync::Arc::downgrade);
    board.frame = frame;
    board.draft = draft;
    std::mem::swap(&mut board.ships, &mut current);
    let placements = layout::arrange(state, &board.ships, devices.iter().map(|t| (t.id, t.half)));
    // Żetony w przestrzeni stołu nie dziedziczą skali ani obrotu modeli GLB.
    // Przy zwykłym przesunięciu wystarczy zmienić transformację.
    let mut old = std::mem::take(&mut board.drawn).into_iter();
    for placement in placements {
        let tr = placement
            .footprint
            .transform(crate::scene::MAT_SURFACE_Y + DISC_H * 0.5);
        if let Some((entity, prev)) = old.next() {
            if prev.disc == placement.disc {
                if prev.footprint != placement.footprint {
                    commands.entity(entity).try_insert(tr);
                }
                board.drawn.push((entity, placement));
                continue;
            }
            commands.entity(entity).try_despawn();
        }
        let Disc::Token(chip) = placement.disc else {
            let mesh = if placement.disc == Disc::Knowledge {
                &assets.knowledge
            } else {
                &assets.supply
            };
            let entity = commands
                .spawn((
                    Name::new("Znacznik misji"),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(assets.mission.clone()),
                    tr,
                ))
                .id();
            board.drawn.push((entity, placement));
            continue;
        };
        let (body, face) = match chip.shape {
            TokenShape::Circular => (&assets.round, &assets.round_top),
            TokenShape::Square => (&assets.square, &assets.square_top),
        };
        let entity = commands
            .spawn((
                Name::new("Żeton"),
                Mesh3d(body.clone()),
                MeshMaterial3d(assets.materials[color_index(chip.color)].clone()),
                tr,
            ))
            .id();
        let top = textured
            .iter()
            .find(|t| t.token == chip.token && t.color == chip.color)
            .map(|t| t.material.clone())
            .or_else(|| {
                let path = texture_path(chip.token);
                if !pack.file_exists(path) {
                    return None;
                }
                let image = server.load(path);
                let material = materials.add(face_material(image.clone(), chip.token, chip.color));
                textured.push(TopTexture {
                    token: chip.token,
                    color: chip.color,
                    material: material.clone(),
                    image,
                    mipped: false,
                });
                Some(material)
            });
        if let Some(top) = top {
            commands.spawn((
                Name::new("Wierzch żetonu"),
                Mesh3d(face.clone()),
                MeshMaterial3d(top),
                Transform::from_xyz(0.0, DISC_H / 2.0 + TOP_LIFT, 0.0)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                ChildOf(entity),
            ));
        }
        board.drawn.push((entity, placement));
    }
    for (entity, _) in old {
        commands.entity(entity).try_despawn();
    }
}

impl TokenDiscs {
    /// Rzut tego samego obrysu co na stole. Etykiety statków omijają żetony.
    /// Promień kursora trafia w rzeczywistą płaszczyznę wierzchu, a sam opis
    /// nie wprowadza klikalnego obszaru nad stołem.
    pub(crate) fn overlay(
        &self,
        ctx: &egui::Context,
        game: &Game,
        window: &Window,
        camera: (&Camera, &GlobalTransform),
        blocked: &mut Vec<egui::Rect>,
    ) {
        let Some(st) = game.state() else { return };
        let (camera, cam) = camera;
        let ray = window
            .cursor_position()
            .filter(|_| !ctx.is_pointer_over_egui())
            .and_then(|pos| camera.viewport_to_world(cam, pos).ok());
        for (entity, placement) in &self.drawn {
            let footprint = placement.footprint;
            let h = crate::scene::MAT_SURFACE_Y + placement.disc.top();
            let cursor = ray
                .and_then(|ray| {
                    ray.plane_intersection_point(Vec3::Y * h, InfinitePlane3d::new(Vec3::Y))
                })
                .map(|p| p.xz());
            let mut r = egui::Rect::NOTHING;
            for corner in footprint.corners() {
                if let Ok(p) = camera.world_to_viewport(cam, Vec3::new(corner.x, h, corner.y)) {
                    r.extend_with(crate::coords::viewport_to_egui(
                        p,
                        window.scale_factor(),
                        ctx.pixels_per_point(),
                    ));
                }
            }
            if r.is_positive() {
                blocked.push(r.expand(1.));
            }
            if cursor.is_some_and(|p| footprint.contains(p)) {
                egui::Tooltip::always_open(
                    ctx.clone(),
                    egui::LayerId::background(),
                    egui::Id::new(("disc", entity)),
                    egui::PopupAnchor::Pointer,
                )
                .gap(12.)
                .show(|ui| {
                    let tip = match placement.disc {
                        Disc::Token(chip) => chip.tip(&game.names, st, placement.at),
                        disc => format!(
                            "{} · {}",
                            t::ship_label(st, placement.at),
                            disc.marker().unwrap().1
                        ),
                    };
                    ui.label(tip);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::{BaseSize, Pose};
    use icewing_core::state::{GameId, PlayerId};

    pub(super) fn ship(owner: PlayerId) -> StateShip {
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
    fn locks_are_only_displayed_on_the_target() {
        let mut st = GameState::new(GameId([0; 16]));
        let mut a = ship(PlayerId::Host);
        a.tokens.insert(Token::Focus, 2);
        a.tokens.insert(Token::Lock { target: 2 }, 1);
        let mut b = ship(PlayerId::Guest);
        b.tokens.insert(Token::Ion, 1);
        st.ships.insert(1, a);
        st.ships.insert(2, b);
        let c1 = chips(&st, 1);
        assert_eq!(c1.len(), 1);
        assert_eq!(c1[0].token, Some(Token::Focus));
        assert_eq!(c1[0].count, 2);
        assert_eq!(c1[0].shape, TokenShape::Circular);
        assert_eq!(st.ships[&1].token_count(Token::Lock { target: 2 }), 1);
        let c2 = chips(&st, 2);
        assert_eq!(c2.len(), 2);
        assert_eq!(c2[0].token, Some(Token::Ion));
        assert_eq!(c2[1].owner, 1);
        assert_eq!(c2[1].token, None);
        assert_eq!(c2[1].color, TokenColor::Red);
        st.ships
            .get_mut(&2)
            .unwrap()
            .tokens
            .insert(Token::Lock { target: 1 }, 1);
        assert_eq!(chips(&st, 1)[1].owner, 2);
        assert_eq!(chips(&st, 2), c2);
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
        st.obstacles.tokens[0].placed_by = Some(PlayerId::Host.into());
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
        assert_eq!(
            t::lock_on(&t::PlayerNames::default(), &st, target),
            "Lock on Guest · Gas 5"
        );
        let incoming = chips(&st, target)[0];
        assert_eq!(incoming.owner, 1);
        assert_eq!(incoming.token, None);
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
    fn reinforce_shows_the_protected_side_with_the_arrow_towards_the_bow() {
        let mut st = GameState::new(GameId([7; 16]));
        let mut s = ship(PlayerId::Host);
        s.tokens.insert(Token::ReinforceFore, 1);
        s.tokens.insert(Token::ReinforceAft, 1);
        st.ships.insert(1, s);
        let names = t::PlayerNames::default();
        let tokens = console::token_syms(1, &st, &names);
        assert_eq!(
            tokens[0],
            (
                Sym::TokenReinforceFore,
                1,
                "Reinforce (fore)\nHost · #1 t".into()
            )
        );
        assert_eq!(
            tokens[1],
            (
                Sym::TokenReinforceAft,
                1,
                "Reinforce (aft)\nHost · #1 t".into()
            )
        );
        for (chip, center) in chips(&st, 1)
            .into_iter()
            .zip([Vec2::new(718., 324.), Vec2::new(307., 725.)])
        {
            let m = face_material(Handle::default(), chip.token, chip.color);
            let pixel = |v| m.uv_transform.transform_point2(Vec2::new(0.5, v)) * 1024.;
            assert!(pixel(0.5).distance(center) < 0.001);
            assert!(pixel(0.).distance(center + 222. * Vec2::X) < 0.001);
            assert!(pixel(1.).distance(center - 222. * Vec2::X) < 0.001);
        }
    }

    #[test]
    fn lock_on_target_names_both_ships_and_uses_the_correct_atlas_center() {
        let mut st = GameState::new(GameId([7; 16]));
        let mut a = ship(PlayerId::Host);
        a.name = "A".into();
        a.tokens.insert(Token::Lock { target: 2 }, 1);
        let mut b = ship(PlayerId::Guest);
        b.name = "B".into();
        b.tokens.insert(Token::Focus, 1);
        st.ships.insert(1, a);
        st.ships.insert(2, b);
        let names = t::PlayerNames::default();
        assert!(chips(&st, 1).is_empty());
        let b = chips(&st, 2);
        assert_eq!(
            b[1].tip(&names, &st, 2),
            "Lock on Guest · #2 B\nFrom Host · #1 A"
        );
        assert_eq!(b[0].tip(&names, &st, 2), "Focus\nGuest · #2 B");
        let m = face_material(Handle::default(), b[1].token, b[1].color);
        assert_eq!(
            m.uv_transform.transform_point2(Vec2::splat(0.5)),
            Vec2::splat(0.41815)
        );
    }
}
