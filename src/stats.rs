use bevy::prelude::*;
use std::collections::VecDeque;

/// One recorded frame.
#[derive(Debug, Clone, Copy)]
struct Frame {
    ms: f32,
    generated: bool,
}

/// Whether the game's frame generation is on, shown as rows under the graph.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FrameGenerationState {
    /// Not in use: the overlay shows nothing about it.
    #[default]
    Off,
    /// On, but not making frames right now (e.g. the frame rate is too low).
    Paused,
    /// Making frames.
    Running,
}

/// Frame generation, reported by the game. The overlay can't detect it.
///
/// Set `state`, and call [`mark_generated`](Self::mark_generated) in every update that shows
/// a generated frame, before [`PerfHudSystems::Sample`](crate::PerfHudSystems::Sample).
/// This assumes each app update puts one frame on screen. Updates that aren't marked count
/// as real frames.
#[derive(Resource, Debug, Clone, Default)]
pub struct FrameGeneration {
    /// Off, paused or running.
    pub state: FrameGenerationState,
    marked: bool,
    /// Mark of the previous update: `Time<Real>`'s delta measures that one.
    previous: bool,
}

impl FrameGeneration {
    /// This update shows a generated frame. Applies to this update only.
    pub fn mark_generated(&mut self) {
        self.marked = true;
    }

    /// Step to the next update; returns whether the one that just ended was generated.
    fn advance(&mut self) -> bool {
        let marked = std::mem::take(&mut self.marked);
        std::mem::replace(&mut self.previous, marked)
    }
}

/// Frames per second over the last second, split into real and generated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRates {
    /// Frames the game rendered, per second.
    pub real: f32,
    /// Generated frames per second.
    pub generated: f32,
}

/// Rolling window of recent frame times, in milliseconds, sampled from `Time<Real>`.
#[derive(Resource, Debug, Clone)]
pub struct FrameStats {
    frames: VecDeque<Frame>,
    capacity: usize,
}

/// Summary of the frames in [`FrameStats`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSummary {
    /// Average frame time of the slowest 1% of frames (ms).
    pub low_1: f32,
    /// Average frame time of the slowest 0.1% of frames (ms).
    pub low_01: f32,
    /// Longest frame (ms).
    pub longest: f32,
}

impl FrameStats {
    /// Keep up to `capacity` frames.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            frames: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Record one real frame's time in milliseconds.
    pub fn push(&mut self, ms: f32) {
        self.push_frame(ms, false);
    }

    /// Record one generated frame's time in milliseconds.
    pub fn push_generated(&mut self, ms: f32) {
        self.push_frame(ms, true);
    }

    fn push_frame(&mut self, ms: f32, generated: bool) {
        if self.frames.len() == self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(Frame { ms, generated });
    }

    /// The most recent `n` frame times, oldest first.
    pub fn recent(&self, n: usize) -> impl Iterator<Item = f32> + '_ {
        self.recent_kinds(n).map(|(ms, _)| ms)
    }

    /// Like [`recent`](Self::recent), with whether each frame was generated.
    pub fn recent_kinds(&self, n: usize) -> impl Iterator<Item = (f32, bool)> + '_ {
        self.frames
            .iter()
            .skip(self.frames.len().saturating_sub(n))
            .map(|f| (f.ms, f.generated))
    }

    /// Real and generated frames per second over the last second, or `None` with no frames.
    pub fn rates(&self) -> Option<FrameRates> {
        let (mut ms, mut real, mut generated) = (0.0, 0u32, 0u32);
        for f in self.frames.iter().rev() {
            ms += f.ms;
            if f.generated {
                generated += 1;
            } else {
                real += 1;
            }
            if ms >= 1000.0 {
                break;
            }
        }
        (ms > 0.0).then(|| FrameRates {
            real: real as f32 * 1000.0 / ms,
            generated: generated as f32 * 1000.0 / ms,
        })
    }

    /// Drop all recorded frames, e.g. after a loading screen.
    pub fn clear(&mut self) {
        self.frames.clear();
    }

    /// Number of frames held.
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// True when no frames are held yet.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// 1% / 0.1% lows and the longest frame, or `None` with no frames.
    pub fn summary(&self) -> Option<FrameSummary> {
        if self.frames.is_empty() {
            return None;
        }
        let mut sorted: Vec<f32> = self.frames.iter().map(|f| f.ms).collect();
        sorted.sort_unstable_by(|a, b| b.total_cmp(a)); // slowest first
        let worst_avg = |fraction: f32| {
            let n = ((sorted.len() as f32 * fraction).ceil() as usize).clamp(1, sorted.len());
            sorted[..n].iter().sum::<f32>() / n as f32
        };
        Some(FrameSummary {
            low_1: worst_avg(0.01),
            low_01: worst_avg(0.001),
            longest: sorted[0],
        })
    }
}

pub(crate) fn sample_frame_time(
    time: Res<Time<Real>>,
    config: Res<crate::PerfHudConfig>,
    mut stats: ResMut<FrameStats>,
    mut generation: ResMut<FrameGeneration>,
) {
    let generated = generation.advance();
    let ms = time.delta_secs() * 1000.0;
    if ms > 0.0 && time.elapsed() >= config.warmup {
        stats.push_frame(ms, generated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lows_and_longest() {
        let mut s = FrameStats::new(1000);
        for _ in 0..990 {
            s.push(10.0);
        }
        for i in 0..10 {
            s.push(20.0 + i as f32); // 20..29
        }
        let sum = s.summary().unwrap();
        assert_eq!(sum.longest, 29.0);
        assert_eq!(sum.low_01, 29.0); // 0.1% of 1000 = 1 frame
        assert!((sum.low_1 - 24.5).abs() < 1e-4); // avg of 20..29
    }

    #[test]
    fn capacity_drops_oldest() {
        let mut s = FrameStats::new(3);
        for v in [1.0, 2.0, 3.0, 4.0] {
            s.push(v);
        }
        assert_eq!(s.recent(10).collect::<Vec<_>>(), vec![2.0, 3.0, 4.0]);
        assert_eq!(s.recent(2).collect::<Vec<_>>(), vec![3.0, 4.0]);
    }

    #[test]
    fn rates_split_real_and_generated() {
        let mut s = FrameStats::new(1000);
        for _ in 0..500 {
            s.push(5.0); // older than a second: not counted
        }
        for _ in 0..50 {
            s.push(10.0);
            s.push_generated(10.0);
        }
        let r = s.rates().unwrap();
        assert!((r.real - 50.0).abs() < 1e-3);
        assert!((r.generated - 50.0).abs() < 1e-3);
        assert_eq!(
            s.recent_kinds(2).collect::<Vec<_>>(),
            vec![(10.0, false), (10.0, true)]
        );
    }

    #[test]
    fn a_mark_lands_on_the_update_it_was_made_in() {
        let mut g = FrameGeneration::default();
        g.mark_generated();
        assert!(!g.advance()); // the update before the marked one
        assert!(g.advance()); // the marked one
        assert!(!g.advance()); // marks don't stick
    }

    #[test]
    fn empty_has_no_summary() {
        assert!(FrameStats::new(10).summary().is_none());
        assert!(FrameStats::new(10).rates().is_none());
    }
}
