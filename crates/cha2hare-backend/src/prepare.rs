use crate::geometry::Geometry;
use cha2hare_core::LayoutReport;
use cha2hare_render::IconSet;
use cha2hare_render::text::Face;
use cha2hare_toolchain::MediaInfo;

/// why: 一次任务的前置产物全部在这里凑齐，渲染与导出只消费它，不再各自重复探测。
pub struct Prepared {
    pub info: MediaInfo,
    pub geometry: Geometry,
    pub report: LayoutReport,
    pub face: Face,
    pub icons: IconSet,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("width", &self.geometry.width)
            .field("height", &self.geometry.height)
            .field("fps", &self.geometry.fps)
            .field("events", &self.report.events.len())
            .field("dropped", &self.report.dropped.len())
            .field("lanes", &self.report.lanes)
            .field("icons", &self.icons.len())
            .finish()
    }
}

impl Prepared {
    pub fn renderer(&self) -> cha2hare_render::Renderer {
        cha2hare_render::Renderer::new(
            self.face.clone(),
            self.icons.clone(),
            &self.geometry.metrics,
        )
    }
}
