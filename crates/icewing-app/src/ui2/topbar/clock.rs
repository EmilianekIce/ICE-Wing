//! Match clock shared by the player and the live observer. The network
//! session owns the clock. Painting a frame never advances the game.
use std::time::Duration;

use bevy_egui::egui::{self, Align2, Color32, Sense, Ui, vec2};
use icewing_net::Session;

use crate::ui2::theme;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MatchClock {
    seconds: u32,
    paused: bool,
}

impl MatchClock {
    pub(crate) fn from_session(s: &Session) -> Self {
        Self::new(
            s.match_time_left(),
            s.clock_paused() || (s.clock_started() && !s.is_live()),
        )
    }

    pub(crate) fn new(left: Duration, paused: bool) -> Self {
        // Keep 00:01 visible until the last fraction of a second has elapsed.
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        Self {
            seconds: seconds as u32,
            paused,
        }
    }

    pub(crate) fn digits(self) -> String {
        format!("{:02}:{:02}", self.seconds / 60, self.seconds % 60)
    }

    pub(crate) fn caption(self) -> &'static str {
        if self.seconds == 0 {
            "TIME UP"
        } else if self.paused {
            "PAUSED"
        } else {
            "TIME"
        }
    }

    pub(crate) fn color(self, normal: Color32, warning: Color32, expired: Color32) -> Color32 {
        match self.seconds {
            0 => expired,
            1..=300 => warning,
            _ if self.paused => warning,
            _ => normal,
        }
    }

    fn tip(self, can_pause: bool) -> &'static str {
        if self.seconds == 0 {
            "Time is up. Finish the current round."
        } else if can_pause && self.paused {
            "Click to resume the clock for both players."
        } else if can_pause {
            "Click to pause the clock for both players.\nFinish the current round when time runs out."
        } else if self.paused {
            "Clock paused. Both players must be connected to resume."
        } else {
            "The clock pauses on disconnect. Blitzwing starts in Planning, other matches in the first System phase."
        }
    }

    fn show(self, ui: &mut Ui, can_pause: bool, planning: Option<Duration>) -> bool {
        let clock = self;
        let th = theme::of(ui);
        let ink = clock.color(th.col.text, th.col.warning, th.col.danger);
        let (width, sense) = if can_pause {
            (76., Sense::click())
        } else {
            (58., Sense::hover())
        };
        let (r, response) = ui.allocate_exact_size(vec2(width, 36.), sense);
        if can_pause {
            use crate::ui2::tutorial::{Target, mark};
            mark(ui, Target::Clock, r);
        }
        let p = ui.painter();
        let bg = if can_pause && response.hovered() {
            th.col.hover
        } else {
            th.col.sunken
        };
        p.rect_filled(r, th.control_radius(), bg);
        let center = r.left_center() + vec2(29., 0.);
        if can_pause {
            let c = r.right_center() - vec2(13., 0.);
            if clock.paused {
                p.add(egui::Shape::convex_polygon(
                    vec![c + vec2(-4., -6.), c + vec2(5., 0.), c + vec2(-4., 6.)],
                    ink,
                    egui::Stroke::NONE,
                ));
            } else {
                for dx in [-3., 3.] {
                    p.rect_filled(
                        egui::Rect::from_center_size(c + vec2(dx, 0.), vec2(3., 12.)),
                        1.,
                        ink,
                    );
                }
            }
        }
        if clock.seconds == 0 {
            p.rect_stroke(r, th.control_radius(), (1., ink), egui::StrokeKind::Inside);
        }
        let plan = planning
            .filter(|_| clock.seconds > 0 && !clock.paused)
            .map(|left| Self::new(left, false).seconds);
        let caption = match plan {
            Some(0) => "PLAN UP".to_owned(),
            Some(seconds) => format!("PLAN {seconds}s"),
            None => clock.caption().to_owned(),
        };
        p.text(
            center - vec2(0., 8.),
            Align2::CENTER_CENTER,
            caption,
            th.font_strong(10.),
            if plan == Some(0) { th.col.danger } else { ink },
        );
        p.text(
            center + vec2(0., 6.),
            Align2::CENTER_CENTER,
            clock.digits(),
            th.font_strong(16.),
            ink,
        );
        let response = response.on_hover_text(clock.tip(can_pause));
        can_pause
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
    }
}

pub(super) fn show(ui: &mut Ui, s: &Session) -> bool {
    if s.campaign().is_some() && !s.clock_paused() {
        // Online campaigns use the round limit. Pausing the match timer
        // would not pause the other player.
        return false;
    }
    if s.state().mission.scenario.is_campaign() {
        // The mission has a round limit only. Retain the pause control for
        // Solo and for sessions restored from a paused save.
        if !s.can_pause_clock() {
            return false;
        }
        let label = if s.clock_paused() { "Resume" } else { "Pause" };
        use crate::ui2::widgets::{Kind, button};
        return ui.add(button(Kind::Secondary, label).small()).clicked();
    }
    MatchClock::from_session(s).show(ui, s.can_pause_clock(), s.planning_time_left())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_clock_accepts_pause_and_resume_clicks_only_while_active() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        for (paused, enabled) in [(false, false), (false, true), (true, true), (true, false)] {
            let clock = MatchClock::new(Duration::from_secs(311), paused);
            let frame = |events| {
                let mut pos = egui::Pos2::ZERO;
                let mut clicked = false;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        pos = ui.cursor().min + vec2(20., 12.);
                        clicked = clock.show(ui, enabled, None);
                    },
                );
                output.textures_delta.clear();
                (pos, clicked)
            };
            let pos = frame(vec![]).0;
            let click = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            assert!(!frame(vec![egui::Event::PointerMoved(pos), click(true)]).1);
            assert_eq!(frame(vec![click(false)]).1, enabled);
        }
    }

    #[test]
    fn match_clock_shows_full_minutes_and_expires_only_at_zero() {
        let clock = |ms| MatchClock::new(Duration::from_millis(ms), false);
        let ink = |ms| clock(ms).color(Color32::WHITE, Color32::YELLOW, Color32::RED);
        assert_eq!(clock(75 * 60_000).digits(), "75:00");
        assert_eq!(clock(300_001).digits(), "05:01");
        assert_eq!(ink(300_001), Color32::WHITE);
        assert_eq!(clock(300_000).digits(), "05:00");
        assert_eq!(ink(300_000), Color32::YELLOW);
        assert_eq!(clock(1).digits(), "00:01");
        assert_eq!(clock(0).digits(), "00:00");
        assert_eq!(ink(0), Color32::RED);
        assert_eq!(MatchClock::new(Duration::ZERO, true).caption(), "TIME UP");
        assert_eq!(
            MatchClock::new(Duration::from_secs(60), true).caption(),
            "PAUSED"
        );
    }
}
