//! Rectangle tweens for blocks that move when the layout changes.
//!
//! GPUI animates per element with `with_animation`, which restarts from scratch; blocks that
//! glide from their old place to a new one need their previous rectangle, kept here by key.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

struct Track {
    from: Rect,
    to: Rect,
    start: Instant,
    born: Instant,
}

/// Remembers where each keyed block was heading and interpolates towards new targets.
pub struct Tweens<K> {
    tracks: HashMap<K, Track>,
    move_for: Duration,
    fade_for: Duration,
    layout: u64,
}

/// Exponential ease-out, like WPF's `ExponentialEase` with `EasingMode=EaseOut`.
fn ease_out_exp(t: f32, exponent: f32) -> f32 {
    (1.0 - (-exponent * t).exp()) / (1.0 - (-exponent).exp())
}

impl<K: Hash + Eq + Clone> Tweens<K> {
    pub fn new(move_for: Duration, fade_for: Duration) -> Self {
        Tweens { tracks: HashMap::new(), move_for, fade_for, layout: 0 }
    }

    /// Whether `layout` is not the one of the last call. While it is, every block is already
    /// heading to its place, so there is nothing to tell the tracks.
    pub fn changed(&mut self, layout: impl Hash) -> bool {
        let mut h = DefaultHasher::new();
        layout.hash(&mut h);
        let new = h.finish();
        std::mem::replace(&mut self.layout, new) != new
    }

    /// Current rectangle and opacity of `key`, now heading to `target`.
    /// The bool is true while the block is still moving or fading in.
    pub fn step(&mut self, key: &K, target: Rect, now: Instant) -> (Rect, f32, bool) {
        let move_for = self.move_for.as_secs_f32();
        let track = self.tracks.entry(key.clone()).or_insert(Track { from: target, to: target, start: now, born: now });
        if track.to != target {
            let current = Self::at(track, now, move_for);
            // Changes under half a pixel snap instead of animating.
            let small = (target.x - current.x).abs() < 0.5
                && (target.y - current.y).abs() < 0.5
                && (target.w - current.w).abs() < 0.5
                && (target.h - current.h).abs() < 0.5;
            *track = Track { from: if small { target } else { current }, to: target, start: now, born: track.born };
        }
        let rect = Self::at(track, now, move_for);
        let fade = (now - track.born).as_secs_f32() / self.fade_for.as_secs_f32();
        let moving = (now - track.start).as_secs_f32() < move_for && track.from != track.to;
        (rect, fade.min(1.0), moving || fade < 1.0)
    }

    fn at(track: &Track, now: Instant, move_for: f32) -> Rect {
        let t = ((now - track.start).as_secs_f32() / move_for).min(1.0);
        let e = ease_out_exp(t, 4.0);
        let lerp = |a: f32, b: f32| a + (b - a) * e;
        Rect { x: lerp(track.from.x, track.to.x), y: lerp(track.from.y, track.to.y), w: lerp(track.from.w, track.to.w), h: lerp(track.from.h, track.to.h) }
    }

    /// Forgets blocks not seen in the last frame.
    pub fn keep_only(&mut self, seen: &std::collections::HashSet<K>) {
        self.tracks.retain(|k, _| seen.contains(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_is_new_once() {
        let mut t = Tweens::<u8>::new(Duration::ZERO, Duration::ZERO);
        assert!(t.changed((1, 100)));
        assert!(!t.changed((1, 100)));
        assert!(t.changed((1, 99)));
    }

    #[test]
    fn moves_then_settles() {
        let mut t = Tweens::new(Duration::from_millis(420), Duration::from_millis(300));
        let start = Instant::now();
        let a = Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 };
        let b = Rect { x: 100.0, ..a };
        let (r, fade, busy) = t.step(&"k", a, start);
        assert_eq!((r, fade, busy), (a, 0.0, true));
        let (r, _, busy) = t.step(&"k", b, start + Duration::from_millis(300));
        assert_eq!(r, a, "starts from where it was");
        assert!(busy);
        let (r, _, _) = t.step(&"k", b, start + Duration::from_millis(400));
        assert!(r.x > 50.0 && r.x < 100.0);
        let (r, fade, busy) = t.step(&"k", b, start + Duration::from_millis(800));
        assert_eq!((r, fade, busy), (b, 1.0, false));
    }
}
