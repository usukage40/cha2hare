use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// why: 渲染要跑几十秒，界面需要一个能从别的线程叫停的开关，渲染循环每帧问一次。
#[derive(Debug, Clone, Default)]
pub struct Control {
    cancel: Arc<AtomicBool>,
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn reset(&self) {
        self.cancel.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::Control;

    #[test]
    fn starts_uncancelled() {
        assert!(!Control::new().is_cancelled());
    }

    #[test]
    fn cancel_is_visible_through_clones() {
        let control = Control::new();
        let other = control.clone();
        other.cancel();
        assert!(control.is_cancelled());
    }

    #[test]
    fn reset_clears_the_flag() {
        let control = Control::new();
        control.cancel();
        control.reset();
        assert!(!control.is_cancelled());
    }
}
