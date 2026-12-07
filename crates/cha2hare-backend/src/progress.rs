//! why: 一次任务要经历下载、探测、布局、渲染、编码多个阶段，进度按阶段报，界面才不必猜百分比从哪来。
use std::time::Instant;

/// why: 各阶段的时间尺度差得很远，fraction只在自己阶段内有意义，跨阶段由stage说明谁在前。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Progress {
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Probing,
    Layout {
        events: usize,
    },
    Rendering {
        frames: usize,
        total: usize,
        seconds: f64,
        fps: f64,
    },
    Encoding {
        frames: usize,
        total: usize,
    },
    Done {
        seconds: f64,
    },
}

impl Progress {
    pub fn fraction(self) -> Option<f64> {
        match self {
            Self::Downloading {
                received,
                total: Some(total),
            } if total > 0 => Some(received as f64 / total as f64),
            Self::Rendering { frames, total, .. } | Self::Encoding { frames, total }
                if total > 0 =>
            {
                Some(frames as f64 / total as f64)
            }
            Self::Done { .. } => Some(1.0),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Downloading { .. } => "下载",
            Self::Probing => "探测",
            Self::Layout { .. } => "布局",
            Self::Rendering { .. } => "渲染",
            Self::Encoding { .. } => "编码",
            Self::Done { .. } => "完成",
        }
    }
}

/// why: 帧率要按最近一段的耗时算，用全程平均会在中途变慢时失真。
#[derive(Debug, Clone)]
pub struct Pace {
    started: Instant,
    last: Instant,
    last_frames: usize,
}

impl Default for Pace {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            last_frames: 0,
        }
    }
}

impl Pace {
    pub fn sample(&mut self, frames: usize) -> f64 {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64().max(1e-6);
        let delta = frames.saturating_sub(self.last_frames);
        self.last = now;
        self.last_frames = frames;
        delta as f64 / elapsed
    }

    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::{Pace, Progress};

    #[test]
    fn reports_fraction_only_where_total_is_known() {
        let known = Progress::Rendering {
            frames: 30,
            total: 120,
            seconds: 1.0,
            fps: 30.0,
        };
        assert!((known.fraction().unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(Progress::Probing.fraction(), None);
        assert_eq!(Progress::Layout { events: 3 }.fraction(), None);
    }

    #[test]
    fn treats_zero_total_as_unknown() {
        let progress = Progress::Encoding {
            frames: 0,
            total: 0,
        };
        assert_eq!(progress.fraction(), None);
    }

    #[test]
    fn download_fraction_needs_a_total() {
        assert_eq!(
            Progress::Downloading {
                received: 5,
                total: None
            }
            .fraction(),
            None
        );
        assert_eq!(
            Progress::Downloading {
                received: 5,
                total: Some(10)
            }
            .fraction(),
            Some(0.5)
        );
    }

    #[test]
    fn done_is_always_complete() {
        assert_eq!(Progress::Done { seconds: 3.0 }.fraction(), Some(1.0));
    }

    #[test]
    fn labels_each_stage_in_chinese() {
        assert_eq!(Progress::Probing.label(), "探测");
        assert_eq!(Progress::Done { seconds: 1.0 }.label(), "完成");
    }

    #[test]
    fn pace_ignores_the_first_instant() {
        let mut pace = Pace::default();
        let fps = pace.sample(0);
        assert!(fps.is_finite());
        assert!(pace.elapsed() >= 0.0);
    }
}
