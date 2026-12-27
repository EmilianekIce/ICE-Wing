//! Match clock shared by the player and the live observer. The network
//! session owns the clock. Painting a frame never advances the game.
use std::time::Duration;

use bevy_egui::egui::{self, Align2, Color32, Sense, Ui, vec2};
use icewing_core::state::Phase;
use icewing_net::{LinkState, Session};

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
            s.state().phase != Phase::Setup && s.link_state() != LinkState::Live,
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

    fn tip(self) -> &'static str {
        if self.seconds == 0 {
            "Time is up. Finish the current round."
        } else if self.paused {
            "Match clock paused. It will resume when both players reconnect."
        } else {
            "The 75-minute clock starts with Planning in round 1 and pauses on disconnect.\nFinish the current round when time runs out."
        }
    }
}

pub(super) fn show(ui: &mut Ui, s: &Session) {
    let clock = MatchClock::from_session(s);
    let th = theme::of(ui);
    let ink = clock.color(th.col.text, th.col.warning, th.col.danger);
    let (r, response) = ui.allocate_exact_size(vec2(58., 36.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, th.control_radius(), th.col.sunken);
    if clock.seconds == 0 {
        p.rect_stroke(r, th.control_radius(), (1., ink), egui::StrokeKind::Inside);
    }
    p.text(
        r.center() - vec2(0., 8.),
        Align2::CENTER_CENTER,
        clock.caption(),
        th.font_strong(10.),
        ink,
    );
    p.text(
        r.center() + vec2(0., 6.),
        Align2::CENTER_CENTER,
        clock.digits(),
        th.font_strong(16.),
        ink,
    );
    response.on_hover_text(clock.tip());
}

#[cfg(test)]
mod tests {
    use super::*;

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
