/// why: 安装进度要能驱动GUI进度条，事件粒度按阶段划分，调用方不必猜测百分比从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Resolving,
    Downloading { received: u64, total: Option<u64> },
    Verifying,
    Extracting,
    Activating,
}

impl Progress {
    pub fn fraction(self) -> Option<f64> {
        match self {
            Self::Downloading {
                received,
                total: Some(total),
            } if total > 0 => Some(received as f64 / total as f64),
            _ => None,
        }
    }
}
