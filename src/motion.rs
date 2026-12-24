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
            Self::Expressive => ms * 3 / 2,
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
    let (_, t) = mode.sample(w, key, active, 95, cx);
    let row = row.on_hover(move |over, _, cx| {
        hovered.update(cx, |v, cx| {
            if *v != *over {
                *v = *over;
                cx.notify();
            }
        })
    });
    (row, if active { t } else { 1. - t })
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

#[derive(Default)]
pub(super) struct Motion {
    pub send: f32,
    pub reply: f32,
    pub pins: f32,
    pub latest: f32,
    pub recording: f32,
    pub search: f32,
    pub clear: f32,
    pub panel: f32,
    pub section: f32,
    pub outgoing: Option<(String, f32)>,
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
        m.outgoing = None;
        if let Some(room) = &self.current {
            w.with_id(SharedString::from(room.id.clone()), |w| {
                m.send = mode
                    .sample(
                        w,
                        "send-motion",
                        self.draft.read(cx).value().trim().is_empty(),
                        110,
                        cx,
                    )
                    .1;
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
                let tail = self.posts.last();
                let (previous, t) =
                    mode.sample(w, "tail-motion", tail.map(|p| p.id.clone()), 140, cx);
                if t < 1.
                    && self.scroll.is_following_tail()
                    && let Some(post) = tail.filter(|p| p.mine)
                    && let Some(prev) = previous
                    && self.posts.iter().rev().nth(1).is_some_and(|p| p.id == prev)
                {
                    m.outgoing = Some((post.id.clone(), t));
                }
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Mode, Track};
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
}
