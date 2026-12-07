use crate::error::{Error, Result};
use std::path::Path;

/// why: 叠到原视频上的成片不能带底色，帧缓冲因此要能表达透明像素，且要与rgb24共用同一套合成接口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Rgb24,
    Rgba32,
}

impl Format {
    pub fn channels(self) -> usize {
        match self {
            Self::Rgb24 => 3,
            Self::Rgba32 => 4,
        }
    }
}

/// why: 合成层只认紧密排列的像素缓冲，尺寸与格式随帧一起传，渲染器不必再猜画面多大。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    format: Format,
    pixels: Vec<u8>,
}

impl Frame {
    /// why: 有原视频时帧来自rgb24解码管道，不透明底可直接叠加，不必先铺一份alpha。
    pub fn new(width: u32, height: u32) -> Self {
        Self::filled(width, height, Format::Rgb24, 0)
    }

    /// why: 无视频时输出要能叠到原视频上，整帧从全透明起步，弹幕才带独立的alpha。
    pub fn alpha(width: u32, height: u32) -> Self {
        Self::filled(width, height, Format::Rgba32, 0)
    }

    fn filled(width: u32, height: u32, format: Format, value: u8) -> Self {
        let len = width as usize * height as usize * format.channels();
        Self {
            width,
            height,
            format,
            pixels: vec![value; len],
        }
    }

    pub fn from_rgb(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        Self::from_pixels(width, height, Format::Rgb24, pixels)
    }

    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        Self::from_pixels(width, height, Format::Rgba32, pixels)
    }

    fn from_pixels(width: u32, height: u32, format: Format, pixels: Vec<u8>) -> Result<Self> {
        let expected = width as usize * height as usize * format.channels();
        if pixels.len() != expected {
            return Err(Error::FrameBuffer {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            format,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    pub fn as_rgb_image(&self) -> Result<image::RgbImage> {
        image::RgbImage::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or_else(|| Error::Internal(String::from("帧缓冲尺寸与输出图片不一致")))
    }

    pub fn as_rgba_image(&self) -> Result<image::RgbaImage> {
        image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or_else(|| Error::Internal(String::from("帧缓冲尺寸与输出图片不一致")))
    }

    /// why: 单帧预览要保留透明区域，按帧自身格式落盘，PNG因此能带alpha。
    pub fn save(&self, path: &Path) -> Result<()> {
        let saved = match self.format {
            Format::Rgb24 => self.as_rgb_image()?.save(path),
            Format::Rgba32 => self.as_rgba_image()?.save(path),
        };
        saved.map_err(|err| Error::image(path, err))
    }
}

#[cfg(test)]
mod tests {
    use super::{Format, Frame};

    #[test]
    fn new_allocates_three_bytes_per_pixel() {
        let frame = Frame::new(4, 3);
        assert_eq!(frame.pixels().len(), 4 * 3 * 3);
        assert!(frame.pixels().iter().all(|&byte| byte == 0));
        assert_eq!(frame.format(), Format::Rgb24);
    }

    #[test]
    fn alpha_frames_start_fully_transparent() {
        let frame = Frame::alpha(2, 2);
        assert_eq!(frame.format(), Format::Rgba32);
        assert_eq!(frame.pixels().len(), 2 * 2 * 4);
        assert!(frame.pixels().iter().all(|&byte| byte == 0));
    }

    #[test]
    fn rejects_pixel_buffer_of_wrong_size() {
        let err = Frame::from_rgb(2, 2, vec![0; 11]).unwrap_err();
        assert!(format!("{err}").contains("帧缓冲"));
        assert!(Frame::from_rgba(2, 2, vec![0; 15]).is_err());
    }

    #[test]
    fn accepts_pixel_buffer_of_exact_size() {
        let frame = Frame::from_rgb(2, 2, vec![7; 12]).unwrap();
        assert_eq!(frame.width(), 2);
        assert_eq!(frame.height(), 2);
        assert!(frame.pixels().iter().all(|&byte| byte == 7));
        assert_eq!(Frame::from_rgba(1, 1, vec![9; 4]).unwrap(), {
            let mut frame = Frame::alpha(1, 1);
            frame.pixels_mut().fill(9);
            frame
        });
    }

    #[test]
    fn exposes_mutable_pixels_for_compositing() {
        let mut frame = Frame::new(1, 1);
        frame.pixels_mut()[0] = 255;
        assert_eq!(frame.pixels()[0], 255);
    }
}
