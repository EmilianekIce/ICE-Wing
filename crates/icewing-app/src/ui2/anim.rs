//! Warstwa animacji interfejsu (D7). Wszystkie widżety biorą czas z egui przez te funkcje,
//! nigdy z `Time` Bevy. Zegar [`UiClock`] siedzi w pamięci kontekstu egui: przy `frozen`
//! (tryb `--script`/`--screenshot`) albo `!enabled` (ustawienie `Animations`) każda animacja
//! jest od pierwszej klatki w stanie końcowym, puls ma stałą fazę, a błysk nie występuje,
//! więc zrzuty są powtarzalne.

use bevy::prelude::Resource;
use bevy_egui::egui::{self, Color32, Id, Vec2};

use super::theme;

/// Zegar animacji interfejsu.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiClock {
    /// Tryb zrzutów i skryptów: nic się nie rusza.
    pub frozen: bool,
    /// Ustawienie gracza `Animations`.
    pub enabled: bool,
}

impl Default for UiClock {
    fn default() -> Self {
        Self {
            frozen: false,
            enabled: true,
        }
    }
}

impl UiClock {
    /// Animacje od razu w stanie końcowym.
    pub fn instant(&self) -> bool {
        self.frozen || !self.enabled
    }
}

fn clock_id() -> Id {
    Id::new("icewing_ui_clock")
}

/// Zapisuje zegar w kontekście (system motywu robi to przy każdej zmianie zasobu).
pub fn install(ctx: &egui::Context, clock: UiClock) {
    ctx.data_mut(|d| d.insert_temp(clock_id(), clock));
}

/// Zegar z kontekstu (domyślny, gdy nikt go nie ustawił).
pub fn clock(ctx: &egui::Context) -> UiClock {
    if crate::mobile::touch_ui() {
        return UiClock {
            frozen: false,
            enabled: false,
        };
    }
    ctx.data(|d| d.get_temp(clock_id())).unwrap_or_default()
}

/// Czas egui w sekundach.
pub fn now(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

/// Otwarcie 0..1 dla stanu `open` w zwykłym czasie motywu (wsuwanie, zanikanie, podświetlenie).
pub fn open(ctx: &egui::Context, id: Id, open: bool) -> f32 {
    open_for(ctx, id, open, theme::get().dur.normal)
}

/// Jak [`open`], z własnym czasem (np. `dur.fast` dla najechania).
pub fn open_for(ctx: &egui::Context, id: Id, open: bool, secs: f32) -> f32 {
    if clock(ctx).instant() {
        return if open { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, open, secs, theme::get().dur.easing)
}

/// Stan płynnego przejścia wartości.
#[derive(Clone, Copy, Default)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// Płynne przejście do `target` w `secs` (wygładzanie z motywu). Zmiana celu w trakcie zaczyna
/// nowe przejście od bieżącej wartości. Pierwsze wywołanie zwraca od razu `target`.
pub fn tween(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    if clock(ctx).instant() {
        if !crate::mobile::touch_ui() {
            ctx.data_mut(|d| d.remove_temp::<Tween>(id));
        }
        return target;
    }
    let t_now = now(ctx);
    let ease = theme::get().dur.easing;
    let value_at = |tw: &Tween, t: f64| {
        let p = if secs <= 0.0 {
            1.0
        } else {
            ((t - tw.start) as f32 / secs).clamp(0.0, 1.0)
        };
        tw.from + (tw.to - tw.from) * ease(p)
    };
    let (value, moving) = ctx.data_mut(|d| {
        let tw = d.get_temp_mut_or_insert_with(id, || Tween {
            from: target,
            to: target,
            start: t_now,
        });
        if tw.to != target {
            let cur = value_at(tw, t_now);
            *tw = Tween {
                from: cur,
                to: target,
                start: t_now,
            };
        }
        let v = value_at(tw, t_now);
        (v, v != tw.to)
    });
    if moving {
        ctx.request_repaint();
    }
    value
}

/// Przesunięcie elementu wsuwanego: przy `t = 0` cały `hidden` (np. szerokość doku), przy
/// `t = 1` zero.
pub fn slide(t: f32, hidden: Vec2) -> Vec2 {
    hidden * (1.0 - t.clamp(0.0, 1.0))
}

/// Kolor z przezroczystością wg postępu `t` (zanikanie).
pub fn fade(color: Color32, t: f32) -> Color32 {
    color.gamma_multiply(t.clamp(0.0, 1.0))
}

/// Puls 0..1 (sinus) o okresie z motywu. Przy zamrożonym zegarze stała faza 1,0.
#[allow(dead_code)] // UI.7: puls otoczek i wskazań
pub fn pulse(ctx: &egui::Context) -> f32 {
    if clock(ctx).instant() {
        return 1.0;
    }
    ctx.request_repaint();
    let period = f64::from(theme::get().dur.pulse);
    let phase = (now(ctx) / period).fract() as f32;
    0.5 - 0.5 * (phase * std::f32::consts::TAU).cos()
}

/// Błysk po zmianie wartości: siła 1..0 i kierunek zmiany.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    pub strength: f32,
    /// `true`, gdy wartość urosła.
    pub rising: bool,
}

impl Flash {
    pub const NONE: Flash = Flash {
        strength: 0.0,
        rising: false,
    };
}

#[derive(Clone, Copy)]
struct FlashState {
    value: i64,
    changed: f64,
    rising: bool,
}

/// Błysk plakietki po zmianie `value` (pierwsze wywołanie zapamiętuje wartość bez błysku).
pub fn flash(ctx: &egui::Context, id: Id, value: i64) -> Flash {
    if crate::mobile::touch_ui() {
        return Flash::NONE;
    }
    let instant = clock(ctx).instant();
    let t_now = now(ctx);
    let secs = f64::from(theme::get().dur.flash);
    let st = ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_insert_with(id, || FlashState {
            value,
            changed: f64::NEG_INFINITY,
            rising: false,
        });
        if st.value != value {
            st.rising = value > st.value;
            st.value = value;
            st.changed = t_now;
        }
        *st
    });
    if instant {
        return Flash::NONE;
    }
    let p = ((t_now - st.changed) / secs).clamp(0.0, 1.0) as f32;
    if p >= 1.0 {
        return Flash::NONE;
    }
    ctx.request_repaint();
    Flash {
        strength: 1.0 - (theme::get().dur.easing)(p),
        rising: st.rising,
    }
}

/// Jednorazowy impuls (użycie żetonu, kliknięcie): `trigger` zaczyna go od nowa; zwraca postęp
/// 0..1 w czasie `dur.slow`, a po końcu (i przy zamrożonym zegarze) `None`.
pub fn burst(ctx: &egui::Context, id: Id, trigger: bool) -> Option<f32> {
    if clock(ctx).instant() {
        return None;
    }
    let t_now = now(ctx);
    if trigger {
        ctx.data_mut(|d| d.insert_temp(id, t_now));
    }
    let start: f64 = ctx.data(|d| d.get_temp(id))?;
    let p = ((t_now - start) as f32 / theme::get().dur.slow).max(0.0);
    if p >= 1.0 {
        ctx.data_mut(|d| d.remove_temp::<f64>(id));
        return None;
    }
    ctx.request_repaint();
    Some(p)
}

#[derive(Clone, Copy)]
struct Swap {
    key: u64,
    start: f64,
}

/// Przenikanie treści po zmianie `key` (np. innego statku w konsoli albo doku): krycie od
/// `SWAP_FROM` do 1 w `dur.normal`. Pierwsze wywołanie i zamrożony zegar: od razu 1.
pub fn swap(ctx: &egui::Context, id: Id, key: u64) -> f32 {
    const SWAP_FROM: f32 = 0.2;
    if crate::mobile::touch_ui() {
        return 1.0;
    }
    let instant = clock(ctx).instant();
    let t_now = now(ctx);
    let st = ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_insert_with(id, || Swap {
            key,
            start: f64::NEG_INFINITY,
        });
        if st.key != key {
            *st = Swap { key, start: t_now };
        }
        *st
    });
    if instant {
        return 1.0;
    }
    let th = theme::get();
    let p = ((t_now - st.start) as f32 / th.dur.normal).clamp(0.0, 1.0);
    if p >= 1.0 {
        return 1.0;
    }
    ctx.request_repaint();
    SWAP_FROM + (1.0 - SWAP_FROM) * (th.dur.easing)(p)
}

/// Odsłanianie elementów po kolei (wyniki kości): element `index` pojawia się `step` sekund po
/// poprzednim, każdy w `dur.fast`. Czas liczy się od pierwszego wywołania z tym `id`, więc
/// grupa widziana pierwszy raz animuje się raz. Zamrożony zegar: od razu 1.
#[allow(dead_code)] // odsłanianie wyników po kolei (D7); taca 2D jej już nie używa, panel walki 12b.8
pub fn reveal(ctx: &egui::Context, id: Id, index: usize, step: f32) -> f32 {
    if clock(ctx).instant() {
        return 1.0;
    }
    let t_now = now(ctx);
    let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || t_now));
    let th = theme::get();
    let p = (((t_now - start) as f32 - index as f32 * step) / th.dur.fast).clamp(0.0, 1.0);
    if p < 1.0 {
        ctx.request_repaint();
    }
    (th.dur.easing)(p)
}

/// Widoczność napisu (np. nazwy fazy) `elapsed` sekund po pojawieniu się: narasta w `fade_in`,
/// trwa, gaśnie w ostatnich `fade_out` z całego czasu `total`; poza tym zakresem 0.
pub fn envelope(elapsed: f32, total: f32, fade_in: f32, fade_out: f32) -> f32 {
    if !(0.0..total).contains(&elapsed) {
        return 0.0;
    }
    let a = if fade_in > 0.0 {
        (elapsed / fade_in).min(1.0)
    } else {
        1.0
    };
    let b = if fade_out > 0.0 {
        ((total - elapsed) / fade_out).min(1.0)
    } else {
        1.0
    };
    a.min(b).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_frozen_never_runs() {
        let ctx = ctx_with(UiClock {
            frozen: true,
            enabled: true,
        });
        assert_eq!(burst(&ctx, Id::new("b"), true), None);
        let live = ctx_with(UiClock::default());
        assert_eq!(burst(&live, Id::new("b"), false), None);
        assert_eq!(burst(&live, Id::new("b"), true), Some(0.0));
    }

    fn ctx_with(clock: UiClock) -> egui::Context {
        let ctx = egui::Context::default();
        install(&ctx, clock);
        ctx
    }

    #[test]
    fn open_is_final_when_frozen() {
        let frozen = UiClock {
            frozen: true,
            enabled: true,
        };
        let ctx = ctx_with(frozen);
        let id = Id::new("x");
        assert_eq!(open(&ctx, id, true), 1.0);
        assert_eq!(open(&ctx, id, false), 0.0);
        assert_eq!(open(&ctx, id, true), 1.0);
        let off = ctx_with(UiClock {
            frozen: false,
            enabled: false,
        });
        assert_eq!(open(&off, id, true), 1.0);
        assert_eq!(open_for(&off, id, false, 1.0), 0.0);
    }

    #[test]
    fn tween_and_pulse_frozen() {
        let ctx = ctx_with(UiClock {
            frozen: true,
            enabled: true,
        });
        let id = Id::new("t");
        assert_eq!(tween(&ctx, id, 10.0, 1.0), 10.0);
        assert_eq!(tween(&ctx, id, 50.0, 1.0), 50.0);
        assert_eq!(pulse(&ctx), 1.0);
        assert_eq!(flash(&ctx, id, 3), Flash::NONE);
        assert_eq!(flash(&ctx, id, 2), Flash::NONE);
    }

    #[test]
    fn running_clock_starts_animations() {
        let ctx = ctx_with(UiClock::default());
        let id = Id::new("t");
        // Pierwsze wywołanie: od razu wartość docelowa, potem przejście trwa.
        assert_eq!(tween(&ctx, id, 10.0, 1.0), 10.0);
        let v = tween(&ctx, id, 20.0, 1.0);
        assert!((10.0..20.0).contains(&v));
        assert_eq!(flash(&ctx, Id::new("f"), 4), Flash::NONE);
        let f = flash(&ctx, Id::new("f"), 3);
        assert!(f.strength > 0.9 && !f.rising);
    }

    #[test]
    fn swap_reveal_frozen_are_final() {
        let ctx = ctx_with(UiClock {
            frozen: true,
            enabled: true,
        });
        let id = Id::new("s");
        assert_eq!(swap(&ctx, id, 1), 1.0);
        assert_eq!(swap(&ctx, id, 2), 1.0);
        assert_eq!(reveal(&ctx, Id::new("r"), 5, 0.1), 1.0);
        let live = ctx_with(UiClock::default());
        // Pierwszy statek bez przenikania; zmiana statku zaczyna od przygaszenia.
        assert_eq!(swap(&live, id, 1), 1.0);
        assert!(swap(&live, id, 2) < 0.5);
        // Pierwsza kość od zera, późniejsze czekają na swoją kolej.
        assert_eq!(reveal(&live, Id::new("r"), 0, 0.1), 0.0);
        assert_eq!(reveal(&live, Id::new("r"), 3, 0.1), 0.0);
    }

    #[test]
    fn envelope_rises_holds_and_falls() {
        assert_eq!(envelope(-0.1, 1.2, 0.2, 0.4), 0.0);
        assert_eq!(envelope(0.0, 1.2, 0.2, 0.4), 0.0);
        assert!((envelope(0.1, 1.2, 0.2, 0.4) - 0.5).abs() < 1e-6);
        assert_eq!(envelope(0.6, 1.2, 0.2, 0.4), 1.0);
        assert!((envelope(1.0, 1.2, 0.2, 0.4) - 0.5).abs() < 1e-5);
        assert_eq!(envelope(1.2, 1.2, 0.2, 0.4), 0.0);
    }

    #[test]
    fn slide_and_fade() {
        assert_eq!(slide(0.0, Vec2::new(300.0, 0.0)), Vec2::new(300.0, 0.0));
        assert_eq!(slide(1.0, Vec2::new(300.0, 0.0)), Vec2::ZERO);
        assert_eq!(fade(Color32::WHITE, 0.0), Color32::TRANSPARENT);
    }
}
