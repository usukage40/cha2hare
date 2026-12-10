//! why: 原生像素缓冲交给GPUI的surface直接采样，采样不了时退回图块，两条路都收在同一元素里。

use crate::player::{Frame, VideoPlayer};
use gpui::{
    App, Bounds, ContentMask, Corners, DevicePixels, Edges, Element, ElementId, Entity,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ObjectFit, Pixels, Refineable,
    Style, StyleRefinement, Styled, Window, point, px, size,
};

/// why: 画面按比例铺满容器，多出来的边留黑，不拉伸。
pub struct VideoView {
    player: Entity<VideoPlayer>,
    style: StyleRefinement,
    object_fit: ObjectFit,
}

/// why: 尺寸与定位交给调用处的样式，元素只管画当前帧。
pub fn video_view(player: Entity<VideoPlayer>) -> VideoView {
    VideoView {
        player,
        style: StyleRefinement::default(),
        object_fit: ObjectFit::Contain,
    }
}

impl VideoView {
    pub fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.object_fit = object_fit;
        self
    }
}

impl Styled for VideoView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for VideoView {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for VideoView {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let width = (f32::from(bounds.size.width) * scale).round().max(1.0) as u32;
        let height = (f32::from(bounds.size.height) * scale).round().max(1.0) as u32;
        let paintables = self
            .player
            .update(cx, |player, _| player.paintables(width, height));
        if let Some(frame) = paintables.frame {
            let (width, height) = frame.size();
            let image_bounds = self.object_fit.get_bounds(
                bounds,
                size(DevicePixels::from(width), DevicePixels::from(height)),
            );
            match frame {
                #[cfg(target_os = "macos")]
                Frame::Native(native) => {
                    window.paint_surface(image_bounds, pixel_buffer(&native));
                }
                Frame::Image(image) => {
                    let _ = window.paint_image(
                        bounds,
                        image_bounds,
                        Corners::default(),
                        0.0,
                        image,
                        0,
                        false,
                    );
                }
            }
            if let Some(overlay) = &paintables.overlay {
                let factor = f32::from(image_bounds.size.width) / overlay.width as f32;
                let mask = ContentMask {
                    bounds: image_bounds,
                    fade_out: Edges {
                        top: px(0.0),
                        right: px(0.0),
                        bottom: px(0.0),
                        left: px(0.0),
                    },
                };
                window.with_content_mask(Some(mask), |window| {
                    for layer in &overlay.layers {
                        let rect = Bounds {
                            origin: point(
                                image_bounds.origin.x + px(layer.left * factor),
                                image_bounds.origin.y + px(layer.top * factor),
                            ),
                            size: size(
                                px(layer.width as f32 * factor),
                                px(layer.height as f32 * factor),
                            ),
                        };
                        let _ = window.paint_image(
                            rect,
                            rect,
                            Corners::default(),
                            0.0,
                            layer.image.clone(),
                            0,
                            false,
                        );
                    }
                });
            }
        }
        for image in paintables.retired_frames {
            let _ = window.drop_image(image);
        }
        for image in paintables.retired_layers {
            let _ = window.drop_image(image);
        }
    }
}

#[cfg(target_os = "macos")]
fn pixel_buffer(
    frame: &alhazen_core::apple::NativeFrame,
) -> core_video::pixel_buffer::CVPixelBuffer {
    use core_foundation::base::TCFType as _;
    // SAFETY: 帧本体持有该缓冲区的引用，这里只按get规则再加一份，交给GPUI的surface长期持有。
    unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_get_rule(frame.as_ptr().cast()) }
}

// why: GPUI的Metal管线只认全范围420f双平面缓冲，其他格式必须退回图块。
#[cfg(target_os = "macos")]
pub(crate) fn drawable(frame: &alhazen_core::apple::NativeFrame) -> bool {
    let buffer = pixel_buffer(frame);
    buffer.get_pixel_format()
        == core_video::pixel_buffer::kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        && buffer.get_plane_count() == 2
}
