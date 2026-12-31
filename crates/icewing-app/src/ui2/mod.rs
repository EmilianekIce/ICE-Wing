//! Nowy interfejs (etap UI; do UI.8 jako `ui2`, żeby nie kolidować z dawnym `ui.rs`).
//!
//! UI.1: motyw ([`theme`]), animacje ([`anim`]), widżety ([`widgets`]), obrazy i ikony z paczki
//! ([`icons`]) oraz galeria i makieta ([`gallery`], `--ui-gallery`). Motyw włącza się na razie
//! tylko w trybie galerii; stare panele zostają w domyślnym stylu do ich przebudowy (UI.3-UI.6).
//!
//! UI.2: ustawienia jako zasób ([`settings`]), układ ekranu ([`layout`]), wybór
//! ([`selection`]) i klawisze ([`hotkeys`]).
//!
//! UI.3: pasek górny ([`topbar`]), kolejka ([`queue`]), komunikaty ([`toasts`]), dziennik
//! z czatem ([`journal`]) i taca kości ([`dice`]); motyw działa od tego kroku także w grze.
//! Panele rysują się w zbiorze [`UiPanels`], po policzeniu układu.
//!
//! UI.4: konsola statku ([`console`]: sekcje i widoki zastępujące, D8) z tarczą ([`dial`]),
//! paskiem akcji ([`action_bar`]), zakładkami `Attack`/`More` ([`more`]); zakładki eskadry
//! i plakietki przeciwnika ([`squad`]).
//!
//! UI.5: karty statków ([`card_view`]: jedna karta, przycinanie, klik; [`card_dock`]: dok,
//! powiększenie, podgląd statku pod kursorem).
//!
//! UI.6: ekran startowy, dołączanie i stany puste ([`start`]), menu gry i nakładki
//! ([`game_menu`]), okno importu ([`import`]), okno ustawień ([`settings`]), ściąga ([`help`]).

pub(crate) mod ability;
pub mod action_bar;
pub mod anim;
pub mod card_dock;
pub mod card_view;
pub mod combat;
pub mod console;
pub mod dial;
pub mod dice;
pub mod gallery;
pub mod game_menu;
pub mod help;
pub mod hotkeys;
pub mod icons;
pub mod import;
pub mod journal;
pub mod layout;
pub mod more;
mod obstacles;
pub mod queue;
pub mod selection;
pub mod settings;
pub mod squad;
pub mod start;
pub mod theme;
pub mod toasts;
pub mod topbar;
mod touch;
mod tutorial;
pub mod widgets;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPreUpdateSet, EguiPrimaryContextPass, egui};

use crate::args::UiGallery;
use crate::data_update::AppSettings;
use crate::game::{Game, GameSet};
use anim::UiClock;
use card_dock::CardsUi;
use layout::{Layout, LayoutFlags, LayoutState};
use selection::Selected;

pub struct UiPlugin {
    /// Tryb galerii albo makiety zamiast zwykłego interfejsu.
    pub gallery: Option<UiGallery>,
    /// Tryb `--script`/`--screenshot`: animacje od razu w stanie końcowym.
    pub frozen: bool,
}

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(UiClock {
            frozen: self.frozen,
            enabled: !crate::mobile::touch_ui(),
        })
        .init_resource::<icons::UiImages>()
        .init_resource::<icons::SymbolFont>()
        .add_systems(Startup, icons::init_symbols)
        .add_systems(Update, icons::load_ui_images);
        // UI.2: ustawienia, wybór, klawisze, układ.
        app.init_resource::<Selected>()
            .init_resource::<selection::AutoNext>()
            .init_resource::<hotkeys::UiCmds>()
            .init_resource::<Layout>()
            .init_resource::<LayoutState>()
            .init_resource::<AppSettings>()
            .init_resource::<settings::SettingsFile>()
            .add_systems(
                Update,
                (
                    selection::arm_auto_next
                        .before(GameSet)
                        .run_if(|g: Res<Game>| !crate::manual::active(&g)),
                    (
                        hotkeys::read_keys.run_if(|game: Res<Game>| !game.joining()),
                        hotkeys::apply_cmds,
                        selection::auto_next_dial.run_if(|g: Res<Game>| !crate::manual::active(&g)),
                        selection::follow_coordinate
                            .run_if(|g: Res<Game>| !crate::manual::active(&g)),
                    )
                        .chain()
                        .after(GameSet),
                    settings::sync_clock,
                    settings::save_settings,
                ),
            )
            .add_systems(PostUpdate, selection::mirror_selection);
        #[cfg(not(target_arch = "wasm32"))]
        if !self.frozen {
            app.add_systems(Update, (settings::restore_window, settings::track_window));
        }
        // UI.3: pasek górny, kolejka, toasty, dziennik, kości.
        app.add_plugins((
            topbar::TopBarPlugin,
            queue::QueuePanelPlugin,
            toasts::ToastsPlugin,
            journal::JournalPlugin,
            dice::DicePlugin,
        ));
        // UI.4: konsola statku, zakładki eskadry, plakietki przeciwnika.
        app.add_plugins(console::ConsolePlugin)
            .add_systems(EguiPrimaryContextPass, squad::squad_ui.in_set(UiPanels));
        // UI.6: ekran startowy, menu gry, import, ustawienia, ściąga.
        app.add_plugins(game_menu::GameMenuPlugin);
        if let Some(mode) = self.gallery {
            app.insert_resource(gallery::GalleryMode(mode));
        } else {
            app.add_systems(
                PreUpdate,
                hotkeys::eat_tab
                    .after(EguiPreUpdateSet::ProcessInput)
                    .before(EguiPreUpdateSet::BeginPass),
            );
        }
    }

    fn finish(&self, app: &mut App) {
        if self.gallery.is_none() {
            // Do czasu pierwszej synchronizacji nie sterujemy lokalnym
            // zapisem z poprzedniego połączenia ani pustym stołem gościa.
            app.configure_sets(
                EguiPrimaryContextPass,
                UiPanels.run_if(|game: Res<Game>| !game.joining()),
            );
            // Motyw (czcionki, styl) także w grze od UI.3; panele po układzie.
            app.add_systems(
                EguiPrimaryContextPass,
                (apply_theme, settings::apply_scale, compute_layout)
                    .chain()
                    .before(UiPanels),
            );
            return;
        }
        // Galeria: stare panele egui nie są rysowane. Podmieniamy cały harmonogram przebiegu
        // egui (bevy_egui nie dodaje do niego własnych systemów), po zbudowaniu wszystkich
        // wtyczek, żeby nie trzeba było zmieniać ich rejestracji.
        app.add_schedule(Schedule::new(EguiPrimaryContextPass));
        app.add_systems(
            EguiPrimaryContextPass,
            (apply_theme, gallery::draw_gallery).chain(),
        );
    }
}

/// Panele nowego interfejsu w przebiegu egui (po motywie i układzie tej klatki).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UiPanels;

/// Motyw i zegar: raz na starcie i ponownie przy zmianie zegara (ustawienie `Animations`).
/// Najpierw same czcionki, styl dopiero w przebiegu, w którym działają: `set_fonts` wchodzi
/// w życie od następnego przebiegu, a styl motywu (przyciski i nagłówki w rodzinie
/// `semibold`) od razu, więc dawny panel narysowany w tym samym przebiegu zatrzymałby program.
fn apply_theme(
    mut contexts: EguiContexts,
    clock: Res<UiClock>,
    symbols: Res<icons::SymbolFont>,
    mut last: Local<Option<UiClock>>,
) -> Result {
    if *last != Some(*clock) {
        let ctx = contexts.ctx_mut()?;
        if !theme::fonts_ready(ctx) {
            ctx.set_fonts(theme::fonts(symbols.0.as_deref().map(Vec::as_slice)));
            return Ok(());
        }
        theme::apply(
            ctx,
            clock.instant(),
            symbols.0.as_deref().map(Vec::as_slice),
        );
        anim::install(ctx, *clock);
        *last = Some(*clock);
    }
    Ok(())
}

/// Układ ekranu w tej klatce (przed panelami, które z niego biorą miejsce). Wyłączny, bo
/// widoczność konsoli zależy od widoków zastępujących (`Takeover::active` czyta świat).
fn compute_layout(world: &mut World) {
    let Some(ctx) = console::egui_ctx(world) else {
        return;
    };
    let game = world.resource::<Game>();
    let in_game = game.session.is_some() && !game.joining();
    let selected = world.resource::<Selected>().ship();
    if crate::mobile::touch_ui() {
        let mut next = touch::compute(world, &ctx, selected);
        queue::fit_queue(world, &mut next);
        world.resource_mut::<Layout>().set_if_neq(next);
        return;
    }
    let prefs = world.resource::<AppSettings>().layout;
    let console_pref = (game.state().map(|st| st.game_id), prefs.collapse_console);
    let slot = world.resource::<AppSettings>().layout_slot;
    if world.resource::<LayoutState>().slot != Some(slot) {
        let mut state = world.resource_mut::<LayoutState>();
        state.slot = Some(slot);
        state.chat_open = false;
        state.applied_console = None;
    }
    if world.resource::<LayoutState>().applied_console != Some(console_pref) {
        world.resource_mut::<console::ConsoleState>().collapsed = prefs.collapse_console;
        world.resource_mut::<LayoutState>().applied_console = Some(console_pref);
    }
    // CardsUi współdzielą widoki mobilne i desktopowe.
    if world.resource::<CardsUi>().panel_open == prefs.hide_cards {
        world.resource_mut::<CardsUi>().panel_open = !prefs.hide_cards;
    }
    let flags = LayoutFlags {
        journal: in_game
            && (world.resource::<AppSettings>().show_journal
                || world.resource::<LayoutState>().chat_open),
        prefs,
        dock: in_game && world.resource::<CardsUi>().panel_open && selected.is_some(),
        console: in_game && console::shown(world),
    };
    // Wysuwanie konsoli (P-D2); zamrożony zegar albo wyłączone animacje: od razu stan końcowy.
    let open = anim::open(&ctx, egui::Id::new("ui2_console_open"), flags.console);
    let mut next = layout::compute_open(ctx.content_rect().size(), flags, open);
    queue::fit_queue(world, &mut next);
    let mut layout = world.resource_mut::<Layout>();
    if *layout != next {
        *layout = next;
    }
}
