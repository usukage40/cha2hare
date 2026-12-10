//! why: 接界面之前先确认引擎在本机能开、出什么帧，问题就不会拖到绘制阶段。

use alhazen_core::VideoFrame;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(path) = std::env::args().nth(1) else {
        return Err("用法: probe <视频文件>".into());
    };
    let player = cha2hare_player::open_engine(path.as_ref())?;
    println!(
        "时长 {:?} 可跳转 {}",
        player.duration(),
        player.is_seekable()
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut seen = 0;
    let mut last = None;
    while Instant::now() < deadline {
        if let Some(frame) = player.current_frame() {
            let pts = frame.pts();
            if last != Some(pts) {
                last = Some(pts);
                seen += 1;
                describe(&frame);
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let stats = player.stats();
    println!(
        "换帧 {seen} 次 后端 {:?} 转换 {}",
        stats.video_backend, stats.conversion
    );
    Ok(())
}

fn describe(frame: &VideoFrame) {
    match frame {
        #[cfg(target_os = "macos")]
        VideoFrame::Native(native) => {
            let (format, planes) = pixel_format(native);
            let luma = luma_range(native).map(|(min, max)| format!("Y {min}..{max}"));
            println!(
                "原生帧 {}x{} 格式 {format:#x} 平面 {planes} {luma:?}",
                native.width, native.height
            );
        }
        VideoFrame::Bgra { width, height, .. } => println!("BGRA {width}x{height}"),
        VideoFrame::Yuv(yuv) => println!("YUV {}x{}", yuv.width, yuv.height),
    }
}

#[cfg(target_os = "macos")]
fn pixel_format(frame: &alhazen_core::apple::NativeFrame) -> (u32, usize) {
    let buffer = wrap(frame);
    (buffer.get_pixel_format(), buffer.get_plane_count())
}

// why: 范围扩展与否只能看样本值：扩展过的Y铺满0到255，只换标签的仍是16到235。
#[cfg(target_os = "macos")]
fn luma_range(frame: &alhazen_core::apple::NativeFrame) -> Option<(u8, u8)> {
    let buffer = wrap(frame);
    if buffer.lock_base_address(0) != core_video::r#return::kCVReturnSuccess {
        return None;
    }
    let width = buffer.get_width_of_plane(0);
    let height = buffer.get_height_of_plane(0);
    let stride = buffer.get_bytes_per_row_of_plane(0);
    // SAFETY: 锁住期间基地址有效，按行取步长访问，只读。
    let (min, max) = unsafe {
        let base = buffer.get_base_address_of_plane(0).cast::<u8>();
        let mut min = u8::MAX;
        let mut max = 0;
        for row in 0..height {
            let line = base.add(row * stride);
            for col in (0..width).step_by(7) {
                let value = *line.add(col);
                min = min.min(value);
                max = max.max(value);
            }
        }
        (min, max)
    };
    let _ = buffer.unlock_base_address(0);
    Some((min, max))
}

#[cfg(target_os = "macos")]
fn wrap(frame: &alhazen_core::apple::NativeFrame) -> core_video::pixel_buffer::CVPixelBuffer {
    use core_foundation::base::TCFType as _;
    // SAFETY: 帧活着缓冲区就活着，这里只按get规则多持一份。
    unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_get_rule(frame.as_ptr().cast()) }
}
