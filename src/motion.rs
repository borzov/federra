//! Keep transitions scoped to consecutive visible frames. A newly mounted row
//! (including backfilled history) starts at its final appearance.
use super::*;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Mode {
    #[default]
    Soft,
    Off,
    Expressive,
}

impl Mode {
    fn duration(self, ms: u64, reduced: bool) -> u64 {
        match self {
            _ if reduced => 0,
            Self::Off => 0,
            Self::Soft => ms,
            Self::Expressive => ms + (ms / 5).max(1),
        }
    }

    pub(super) fn apply(self, cx: &mut App) {
        #[cfg(target_os = "macos")]
        let reduced =
            objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        #[cfg(not(target_os = "macos"))]
        let reduced = false;
        cx.set_reduce_motion(reduced || self == Self::Off);
    }

    pub(super) fn sample<T: Clone + PartialEq + 'static>(
        self,
        w: &mut Window,
        key: impl Into<ElementId>,
        value: T,
        ms: u64,
        cx: &App,
    ) -> (T, f32) {
        let duration = self.duration(ms, cx.reduce_motion());
        if duration == 0 || !w.is_visible() {
            return (value, 1.);
        }
        w.with_global_id(key.into(), |id, w| {
            w.with_element_state(id, |state: Option<Track<T>>, w| {
                let mut track = state.unwrap_or_else(|| Track::new(value.clone()));
                let frame = track.step(value, Instant::now(), duration);
                if frame.1 < 1. {
                    w.request_animation_frame();
                }
                (frame, track)
            })
        })
    }
    pub(super) fn scalar(
        self,
        w: &mut Window,
        key: impl Into<ElementId>,
        target: f32,
        ms: u64,
        cx: &App,
    ) -> f32 {
        let duration = self.duration(ms, cx.reduce_motion());
        if duration == 0 || !w.is_visible() {
            return target;
        }
        w.with_global_id(key.into(), |id, w| {
            w.with_element_state(id, |state: Option<ScalarTrack>, w| {
                let mut track = state.unwrap_or_else(|| ScalarTrack::new(target));
                let (value, active) = track.step(target, Instant::now(), duration);
                if active {
                    w.request_animation_frame();
                }
                (value, track)
            })
        })
    }
}

// Hover state belongs to a mounted row, not the session or the history.
pub(super) fn hover(
    mode: Mode,
    w: &mut Window,
    cx: &mut App,
    key: String,
    row: Stateful<Div>,
) -> (Stateful<Div>, f32) {
    let hovered = w.use_keyed_state(key.clone(), cx, |_, _| false);
    let active = *hovered.read(cx);
    let value = mode.scalar(w, key, f32::from(active), if active { 95 } else { 65 }, cx);
    let row = row.on_hover(move |over, _, cx| {
        hovered.update(cx, |v, cx| {
            if *v != *over {
                *v = *over;
                cx.notify();
            }
        })
    });
    (row, value)
}

struct ScalarTrack {
    current: f32,
    from: f32,
    target: f32,
    start: Option<Instant>,
    duration: u64,
}

impl ScalarTrack {
    fn new(target: f32) -> Self {
        Self {
            current: target,
            from: target,
            target,
            start: None,
            duration: 0,
        }
    }

    fn step(&mut self, value: f32, now: Instant, ms: u64) -> (f32, bool) {
        if ms == 0 {
            self.current = value;
            self.from = value;
            self.target = value;
            self.start = None;
            self.duration = 0;
            return (value, false);
        }
        if (value - self.target).abs() > f32::EPSILON {
            self.from = self.current;
            self.target = value;
            let remaining = (self.target - self.from).abs().clamp(0.15, 1.);
            self.duration = ((ms as f32) * remaining).round().max(1.) as u64;
            self.start = Some(now);
        }
        if let Some(start) = self.start {
            let elapsed = now.duration_since(start);
            if elapsed < Duration::from_millis(self.duration) {
                let t = elapsed.as_secs_f32() * 1000. / self.duration as f32;
                let eased = 1. - (1. - t).powi(3);
                self.current = self.from + (self.target - self.from) * eased;
                return (self.current, true);
            }
        }
        self.start = None;
        self.current = self.target;
        self.from = self.target;
        (self.current, false)
    }
}

struct Track<T> {
    target: T,
    from: Option<(T, Instant)>,
}
impl<T: Clone + PartialEq> Track<T> {
    fn new(target: T) -> Self {
        Self { target, from: None }
    }
    fn step(&mut self, value: T, now: Instant, ms: u64) -> (T, f32) {
        if value != self.target {
            self.from = Some((std::mem::replace(&mut self.target, value), now));
        }
        if let Some((old, start)) = &self.from {
            let elapsed = now.duration_since(*start);
            if elapsed < Duration::from_millis(ms) {
                let t = elapsed.as_secs_f32() * 1000. / ms as f32;
                return (old.clone(), 1. - (1. - t).powi(3));
            }
        }
        self.from = None;
        (self.target.clone(), 1.)
    }
}

// Measure the unconstrained row once it is mounted, then reveal it from the
// bottom of the viewport. The list keeps ownership of scrolling and hit tests.
pub(super) struct Reveal {
    measured: std::rc::Rc<std::cell::Cell<Pixels>>,
    from: Pixels,
    pub progress: f32,
}

impl Default for Reveal {
    fn default() -> Self {
        Self {
            measured: Default::default(),
            from: px(0.),
            progress: 1.,
        }
    }
}

impl Reveal {
    fn height(&self) -> Pixels {
        self.from + (self.measured.get() - self.from) * self.progress
    }

    pub fn wrap(&self, row: impl IntoElement) -> Div {
        let measured = self.measured.clone();
        div()
            .w_full()
            .flex_none()
            .when(self.progress < 1., |d| d.h(self.height()).overflow_hidden())
            .on_children_prepainted(move |children, _, _| measured.set(children[0].size.height))
            .child(row)
    }
}

// Only the masked local echo travels. The real row still determines layout and status.
pub(super) struct Outgoing {
    pub id: String,
    pub text: SharedString,
    pub source: Bounds<Pixels>,
    pub target: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub bridging: bool,
    start: Instant,
    pub rise: f32,
    pub narrow: f32,
}

impl Outgoing {
    pub fn new(id: String, text: String, source: Bounds<Pixels>) -> Self {
        Self {
            id,
            text: text.into(),
            source,
            target: Default::default(),
            bridging: false,
            start: Instant::now(),
            rise: 0.,
            narrow: 0.,
        }
    }

    fn advance(&mut self, elapsed: Duration, ms: u64) -> bool {
        if elapsed >= Duration::from_millis(ms) {
            return false;
        }
        let t = elapsed.as_secs_f32() * 1000. / ms as f32;
        self.rise = 1. - (1. - t).powi(3);
        let x = (t * 2.1).min(1.);
        self.narrow = x * x * (3. - 2. * x);
        true
    }

    pub fn landed(&self) -> f32 {
        ((self.rise - 0.98) * 50.).clamp(0., 1.)
    }

    pub fn destination(&self, bubble: Div) -> Div {
        let target = self.target.clone();
        // Cross-fading two translucent copies briefly lightens the bubble and blurs text.
        bubble.opacity(0.).child(
            canvas(move |bounds, _, _| target.set(bounds), |_, _, _, _| ())
                .absolute()
                .inset_0(),
        )
    }
}

#[derive(Default)]
pub(super) struct Navigation {
    depth: Option<usize>,
    compact: bool,
    gesture: Option<(f32, f32)>,
    dragging: bool,
    from: f32,
    start: Option<Instant>,
    pub offset: f32,
}

impl Navigation {
    fn scroll(&mut self, phase: TouchPhase, x: f32, y: f32, width: f32) -> bool {
        if phase == TouchPhase::Started {
            self.gesture = Some((0., 0.));
            self.dragging = false;
        }
        let Some((dx, dy)) = &mut self.gesture else {
            return false;
        };
        *dx += x;
        *dy += y;
        if !self.dragging && (*dx < -8. || (dy.abs() >= 8. && *dx < dy.abs() * 1.5)) {
            self.gesture = None;
            return false;
        }
        self.dragging |= *dx >= 8. && *dx > dy.abs() * 1.5;
        if self.dragging {
            self.offset = (*dx / width).clamp(0., 1.);
            self.start = None;
        }
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.gesture = None;
            if std::mem::take(&mut self.dragging) {
                self.from = self.offset;
                self.start = Some(Instant::now());
                return phase == TouchPhase::Ended && self.offset >= 0.35;
            }
        }
        false
    }

    pub fn update(&mut self, depth: usize, mode: Mode, w: &mut Window, cx: &App) {
        let compact = w.viewport_size().width < px(view::COMPACT_WIDTH);
        if self.compact != compact {
            *self = Self {
                compact,
                ..Default::default()
            };
        }
        let old = self.depth.replace(depth).unwrap_or(depth);
        if old != depth {
            self.gesture = None;
            self.dragging = false;
            self.from = if depth > old {
                1.
            } else {
                -0.16 * (1. - self.offset)
            };
            self.start = Some(Instant::now());
        }
        let ms = mode.duration(if self.from < 0. { 165 } else { 200 }, cx.reduce_motion());
        if ms == 0 || !w.is_visible() {
            self.start = None;
            self.offset = 0.;
        } else if let Some(start) = self.start {
            let t = (start.elapsed().as_secs_f32() * 1000. / ms as f32).min(1.);
            self.offset = self.from * (1. - t).powi(3);
            if t < 1. {
                w.request_animation_frame()
            } else {
                self.start = None
            }
        }
    }
}

impl Messenger {
    pub(super) fn back_gesture(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        let ScrollDelta::Pixels(delta) = e.delta else {
            return;
        };
        let width = f32::from(w.viewport_size().width);
        let compact = width < view::COMPACT_WIDTH;
        let info = self.can_leave_room_info();
        let gallery = self
            .media
            .as_ref()
            .is_some_and(|p| p.gallery && p.image.is_none());
        if self.busy
            || self.action_menu.is_some()
            || self.room_menu.is_some()
            || self.in_settings
            || self.privacy.locked
            || (self.has_modal_overlay() && !gallery)
            || !(info
                || gallery
                || compact
                    && self.panel == Panel::Chats
                    && self.current.is_some()
                    && !self.rooms_only
                    && self.thread.is_none()
                    && self.query.is_none()
                    && self.archive.is_none()
                    && self.pending_delete.is_none()
                    && self.reaction_target.is_none()
                    && !self.emoji_picker
                    && self.poll_draft.is_none()
                    && self.selected_posts.is_empty()
                    && !self.inline_recording())
        {
            return;
        }
        let start = if compact {
            0.
        } else {
            let sidebar = self.appearance.sidebar_width(width);
            if info && width >= sidebar + drawer::WIDTH + 434. {
                width - drawer::WIDTH
            } else {
                sidebar
            }
        };
        if e.touch_phase == TouchPhase::Started && f32::from(e.position.x) < start {
            return;
        }
        let dragging = self.navigation.dragging;
        let back =
            self.navigation
                .scroll(e.touch_phase, delta.x.into(), delta.y.into(), width - start);
        if dragging || self.navigation.dragging || back {
            cx.stop_propagation();
            cx.notify();
        }
        if back {
            if gallery || info {
                self.escape(w, cx);
            } else {
                self.show_rooms(w, cx);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Motion {
    pub send: f32,
    pub pill: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    pub outgoing: Option<Outgoing>,
    pub reply: f32,
    pub pins: f32,
    pub latest: f32,
    pub recording: f32,
    pub search: f32,
    pub clear: f32,
    pub panel: f32,
    pub section: f32,
    pub tail: Reveal,
    pub outbox: Reveal,
}
impl Messenger {
    pub(super) fn update_motion(&mut self, drawer: bool, w: &mut Window, cx: &App) {
        let mode = self.appearance.motion;
        let m = &mut self.motion;
        m.panel = mode.sample(w, "panel-motion", drawer, 180, cx).1;
        m.section = mode.sample(w, "section-motion", self.panel, 130, cx).1;
        m.search = mode
            .sample(w, "search-motion", self.global.is_some(), 110, cx)
            .1;
        m.clear = mode
            .sample(
                w,
                "clear-motion",
                !self.search.read(cx).value().is_empty(),
                100,
                cx,
            )
            .1;
        m.recording = mode
            .sample(
                w,
                "record-motion",
                self.media.as_ref().is_some_and(|p| p.recording.is_some()),
                140,
                cx,
            )
            .1;
        m.tail.progress = 1.;
        if let Some(send) = &mut m.outgoing {
            let visible = self.pending.iter().any(|p| !p.failed && p.id == send.id)
                || self.posts.last().is_some_and(|p| p.mine && p.id == send.id);
            if visible
                && self.scroll.is_following_tail()
                && w.is_visible()
                && self.thread.is_none()
                && self.archive.is_none()
                && self.selected_posts.is_empty()
                && self.editing.is_none()
                && self.media.is_none()
                && self.poll_draft.is_none()
                && m.pill.get().size.width == send.source.size.width
                && self.draft.read(cx).value().is_empty()
                && send.advance(send.start.elapsed(), mode.duration(210, cx.reduce_motion()))
            {
                w.request_animation_frame();
            } else {
                if send.bridging {
                    self.pending.retain(|p| p.id != send.id);
                }
                m.outgoing = None;
            }
        }
        if let Some(room) = &self.current {
            w.with_id(SharedString::from(room.id.clone()), |w| {
                let empty = self.draft.read(cx).value().trim().is_empty();
                m.send = mode.scalar(w, "send-motion", if empty { 0. } else { 1. }, 160, cx);
                m.reply = mode
                    .sample(w, "reply-motion", self.reply.is_some(), 140, cx)
                    .1;
                m.pins = mode.sample(w, "pins-motion", self.pins.expanded, 140, cx).1;
                m.latest = mode
                    .sample(
                        w,
                        "latest-motion",
                        !self.scroll.is_following_tail(),
                        130,
                        cx,
                    )
                    .1;
                let following = self.scroll.is_following_tail();
                let pending = !self.pending.is_empty();
                let (was_pending, q) = mode.sample(w, "outbox-motion", pending, 180, cx);
                let tail = self.posts.last().filter(|_| following);
                let (previous, t) =
                    mode.sample(w, "tail-motion", tail.map(|p| p.id.clone()), 180, cx);
                if t < 1.
                    && let Some(post) = tail
                    && let Some(prev) = previous
                    && self.posts.iter().rev().nth(1).is_some_and(|p| p.id == prev)
                {
                    if t == 0. {
                        // Acknowledgement can replace a partly visible queue with a bubble.
                        m.tail.from = if post.mine && was_pending && !pending {
                            m.outbox.height()
                        } else {
                            px(0.)
                        };
                    }
                    m.tail.progress = m
                        .outgoing
                        .as_ref()
                        .filter(|s| s.id == post.id)
                        .map_or(t, |s| s.rise.max(t));
                }
                m.outbox.progress = match (pending, following) {
                    (false, _) => 0.,
                    (true, false) => 1.,
                    (true, true) => m
                        .outgoing
                        .as_ref()
                        .filter(
                            |send| matches!(self.pending.as_slice(), [item] if item.id == send.id),
                        )
                        .map_or(q, |send| send.rise),
                };
            });
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn back_swipes_lock_direction_and_allow_reversal() {
        use super::TouchPhase::*;
        let mut n = super::Navigation::default();
        for (x, y, reverse, end, back) in [
            (14., 30., 160., Ended, false),
            (160., 0., 0., Cancelled, false),
            (200., 0., -180., Ended, false),
            (150., 2., 0., Ended, true),
        ] {
            n.scroll(Started, x, y, 400.);
            n.scroll(Moved, reverse, 0., 400.);
            assert_eq!(n.scroll(end, 0., 0., 400.), back);
            assert!(!n.dragging);
        }
    }

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn compact_swipe_returns_to_rooms_without_cancelling_a_reply() {
        use super::{
            Messenger, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase::*, point, px, size,
        };
        use gpui_kit::test::TestWindowExt;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.show(crate::scroll::page(0..4, false));
            v.reply = Some("$1".into());
            v
        });
        cx.simulate_resize(size(px(420.), px(480.)));
        cx.update(|w, cx| w.render_frame(cx));
        for (phase, dx) in [(Started, 0.), (Moved, 168.), (Ended, 0.)] {
            cx.simulate_event(ScrollEvent {
                position: point(px(110.), px(215.)),
                delta: ScrollDelta::Pixels(point(px(dx), px(0.))),
                touch_phase: phase,
                ..Default::default()
            });
        }
        cx.update(|_, cx| {
            assert!(view.read(cx).rooms_only);
            assert_eq!(view.read(cx).reply.as_deref(), Some("$1"));
        });
    }

    use super::{Duration, Instant, Mode, Track};
    #[test]
    fn outgoing_finishes_narrowing_before_it_lands_and_can_stop_immediately() {
        let mut send = super::Outgoing::new("txn".into(), "sample".into(), Default::default());
        assert!(send.advance(Duration::from_millis(160), 320));
        assert_eq!(send.narrow, 1.);
        assert!(send.rise > 0. && send.rise < 1.);
        assert!(!send.advance(Duration::from_millis(320), 320));
        assert!(!send.advance(Duration::ZERO, 0));
    }

    #[test]
    fn first_frame_is_static_and_rerender_does_not_restart() {
        let now = Instant::now();
        let mut track = Track::new(1);
        assert_eq!(track.step(1, now, 100).1, 1.);
        assert_eq!(track.step(2, now, 100), (1, 0.));
        let halfway = now + Duration::from_millis(50);
        assert_eq!(track.step(2, halfway, 100), (1, 0.875));
        assert_eq!(track.step(3, halfway, 100), (2, 0.));
        assert_eq!(track.step(3, halfway, 0), (3, 1.));
        assert_eq!(track.step(3, halfway, 100), (3, 1.));
    }
    #[test]
    fn a_completed_transition_stays_idle_until_the_next_change() {
        let now = Instant::now();
        let mut track = Track::new(false);
        track.step(true, now, 110);
        let end = now + Duration::from_millis(110);
        assert_eq!(track.step(true, end, 110), (true, 1.));
        assert!(track.from.is_none());
        assert_eq!(track.step(true, end, 200), (true, 1.));
    }

    #[test]
    fn reduced_motion_wins_over_expressive() {
        assert_eq!(Mode::Soft.duration(140, false), 140);
        assert_eq!(Mode::Off.duration(140, false), 0);
        assert_eq!(Mode::Expressive.duration(140, true), 0);
        assert!(Mode::Expressive.duration(140, false) > 140);
    }

    #[test]
    fn hover_reversal_continues_from_current_value_without_snapping() {
        let now = Instant::now();
        let mut track = super::ScalarTrack::new(0.);
        assert_eq!(track.step(1., now, 100), (0., true));
        let (mid, active) = track.step(1., now + Duration::from_millis(30), 100);
        assert!(active && mid > 0.4 && mid < 0.8, "mid={mid}");
        // Reversing mid-flight starts from `mid`, never snapping to 1.0.
        let (rev_start, rev_active) = track.step(0., now + Duration::from_millis(30), 100);
        assert!(rev_active);
        assert!((rev_start - mid).abs() < 1e-4, "{rev_start} vs {mid}");
        let (rev_later, _) = track.step(0., now + Duration::from_millis(55), 100);
        assert!(rev_later < mid && rev_later >= 0., "rev_later={rev_later}");
        assert_eq!(
            track.step(0., now + Duration::from_millis(200), 100),
            (0., false)
        );
    }
}
