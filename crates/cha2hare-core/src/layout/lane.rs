//! why: 轨道要等前一条尾巴进画面并留出间距才释放，否则相邻弹幕会重叠。

#[derive(Debug, Clone)]
pub struct LaneTracker {
    free_at: Vec<f64>,
}

impl LaneTracker {
    pub fn new(lanes: u32) -> Self {
        Self {
            free_at: vec![f64::NEG_INFINITY; lanes as usize],
        }
    }

    pub fn acquire(&mut self, start: f64) -> Option<u32> {
        let index = self.free_at.iter().position(|&free| free <= start)?;
        self.free_at[index] = f64::INFINITY;
        Some(index as u32)
    }

    pub fn release(&mut self, lane: u32, free_at: f64) {
        if let Some(slot) = self.free_at.get_mut(lane as usize) {
            *slot = free_at;
        }
    }

    pub fn len(&self) -> usize {
        self.free_at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.free_at.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::LaneTracker;

    #[test]
    fn takes_lowest_free_lane() {
        let mut tracker = LaneTracker::new(3);
        assert_eq!(tracker.acquire(0.0), Some(0));
        assert_eq!(tracker.acquire(0.0), Some(1));
        assert_eq!(tracker.acquire(0.0), Some(2));
    }

    #[test]
    fn returns_none_when_all_busy() {
        let mut tracker = LaneTracker::new(1);
        assert_eq!(tracker.acquire(0.0), Some(0));
        assert_eq!(tracker.acquire(0.0), None);
    }

    #[test]
    fn accepts_release_exactly_at_start() {
        let mut tracker = LaneTracker::new(1);
        assert_eq!(tracker.acquire(0.0), Some(0));
        tracker.release(0, 2.0);
        assert_eq!(tracker.acquire(1.999), None);
        assert_eq!(tracker.acquire(2.0), Some(0));
    }

    #[test]
    fn empty_tracker_never_acquires() {
        let mut tracker = LaneTracker::new(0);
        assert!(tracker.is_empty());
        assert_eq!(tracker.acquire(0.0), None);
    }

    #[test]
    fn ignores_release_for_unknown_lane() {
        let mut tracker = LaneTracker::new(1);
        tracker.release(9, 0.0);
        assert_eq!(tracker.len(), 1);
    }
}
