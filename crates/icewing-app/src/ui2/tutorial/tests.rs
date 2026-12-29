use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

struct Dialog {
    ctx: egui::Context,
    screen: Rect,
    tutorial: Tutorial,
}

impl Dialog {
    fn new(width: f32, height: f32) -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        Self {
            ctx,
            screen: Rect::from_min_size(Pos2::ZERO, vec2(width, height)),
            tutorial: Tutorial::Closed,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..default()
            },
            |ui| self.tutorial.ask(ui.ctx()),
        );
        output.textures_delta.clear();
        output
    }

    fn visible(&mut self, label: &str) -> Pos2 {
        self.frame(vec![]);
        let frame = self.frame(vec![]);
        for item in frame.shapes.into_iter().rev() {
            if let egui::Shape::Text(text) = item.shape
                && text.galley.text() == label
            {
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                assert!(
                    self.screen.contains_rect(rect) && item.clip_rect.contains_rect(rect),
                    "{label} clipped at {rect:?}, screen {:?}, clip {:?}",
                    self.screen,
                    item.clip_rect
                );
                return rect.center();
            }
        }
        panic!("Missing {label} on {:?}", self.tutorial);
    }

    fn click(&mut self, label: &str) {
        let pos = self.visible(label);
        let click = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), click(true)]);
        self.frame(vec![click(false)]);
    }

    fn press(&mut self, key: Key) {
        let input = |pressed| Event::Key {
            key,
            pressed,
            physical_key: None,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![input(true), input(false)]);
    }
}

#[test]
fn offer_skip_and_reopen_from_the_menu() {
    let mut dialog = Dialog::new(1064., 640.);
    dialog.tutorial.offer(&AppSettings::default());
    assert_eq!(dialog.tutorial, Tutorial::Welcome);
    dialog.click("Play now");
    assert_eq!(dialog.tutorial, Tutorial::Closed);
    let old: AppSettings = ron::from_str("(seen_help: true)").unwrap();
    dialog.tutorial.offer(&old);
    assert_eq!(dialog.tutorial, Tutorial::Closed);
    dialog.tutorial = Tutorial::Start;
    dialog.tutorial.offer(&old);
    assert_eq!(dialog.tutorial, Tutorial::Start);
}

#[test]
fn accepts_the_first_prompt_or_skips_with_escape() {
    for size in [(1064., 640.), (1920., 1080.)] {
        let mut d = Dialog::new(size.0, size.1);
        d.tutorial.offer(&AppSettings::default());
        d.click("Start tutorial");
        assert_eq!(d.tutorial, Tutorial::Start);
        d.tutorial = Tutorial::Welcome;
        d.press(Key::Escape);
        assert_eq!(d.tutorial, Tutorial::Closed);
    }
}

#[test]
fn highlights_use_only_visible_controls() {
    let ctx = egui::Context::default();
    let id = Id::new("practice_targets");
    let r = Rect::from_min_size(Pos2::ZERO, vec2(80., 80.));
    record(&ctx, Target::Roll, r);
    assert!(ctx.data(|d| d.get_temp::<Marks>(id)).is_none());
    ctx.data_mut(|d| d.insert_temp(id, true));
    let mut output = ctx.run_ui(Default::default(), |ui| {
        ui.set_clip_rect(r);
        mark(ui, Target::Roll, r.translate(vec2(0., 60.)));
        mark(ui, Target::Done, r.translate(vec2(0., 180.)));
    });
    output.textures_delta.clear();
    let shown = ctx.data_mut(|d| d.remove_temp::<Marks>(id)).unwrap();
    assert_eq!(shown.get(Target::Roll).unwrap().height(), 20.);
    assert_eq!(shown.get(Target::Done), None);
    assert!(ctx.data(|d| d.get_temp::<Marks>(id)).is_none());
}

#[test]
fn card_preview_leaves_the_coach_and_click_target_visible() {
    for size in [vec2(1064., 640.), vec2(1280., 720.), vec2(1920., 1080.)] {
        let board = layout::compute(
            size,
            layout::LayoutFlags {
                dock: true,
                console: true,
                ..default()
            },
        );
        let preview = zoom_area(&board);
        assert!(preview.left() >= board.center.left() + PANEL_W);
        assert!(preview.right() <= board.card_dock.left());
        assert!(preview.width() >= layout::DOCK_W);
    }
}

#[test]
fn touch_guide_respects_navigation_and_moves_away_from_targets() {
    for (width, height) in [(320., 320.), (360., 800.), (640., 320.), (844., 390.)] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        let target = Rect::from_min_size(pos2(8., 56.), vec2(128., 44.));
        for hidden in [true, false] {
            let rect = touch_rect(screen, Some(target), hidden);
            assert!(screen.shrink2(vec2(0., 48.)).contains_rect(rect));
            assert!(!rect.intersects(target));
            assert_eq!(rect.width() <= 44., hidden);
        }
    }
}

#[test]
fn each_card_lesson_follows_selection_dock_and_scrolling() {
    use crate::game::practice::CardLesson::*;
    use lessons::card_hint;
    for (lesson, target, card) in [
        (OpenFoils(1), Target::Upgrade(1), "Servomotor S-foils"),
        (
            HeightenedPerception(0),
            Target::Upgrade(0),
            "Heightened Perception",
        ),
        (RecoverForce, Target::Card, "Luke Skywalker"),
    ] {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(120., 96.));
        let mut marks = Marks(vec![(Target::CardHandle, rect)]);
        assert_eq!(card_hint(lesson, false, &marks).target, Some(Target::Ship));
        assert_eq!(
            card_hint(lesson, true, &marks).target,
            Some(Target::CardHandle)
        );
        marks.0.clear();
        marks
            .0
            .push((target, Rect::from_min_size(Pos2::ZERO, vec2(120., 2.))));
        assert!(card_hint(lesson, true, &marks).target.is_none());
        marks.0 = vec![
            (Target::Card, rect),
            (Target::Upgrade(0), rect),
            (Target::Upgrade(1), rect),
        ];
        let hint = card_hint(lesson, true, &marks);
        assert_eq!(hint.target, Some(target));
        assert!(hint.body.contains(card) && hint.body.to_lowercase().contains("click"));
    }
}
