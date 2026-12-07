use crate::error::{Error, Result};
use std::path::Path;

/// why: 合成层只认rgb24紧密排列的缓冲，尺寸随帧一起传，渲染器不必再猜画面多大。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        let len = width as usize * height as usize * 3;
        Self {
            width,
            height,
            pixels: vec![0u8; len],
        }
    }

    pub fn from_rgb(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        let expected = width as usize * height as usize * 3;
        if pixels.len() != expected {
            return Err(Error::FrameBuffer {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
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

    pub fn save(&self, path: &Path) -> Result<()> {
        self.as_rgb_image()?
            .save(path)
            .map_err(|err| Error::image(path, err))
    }
}

#[cfg(test)]
mod tests {
    use super::Frame;

    #[test]
    fn new_allocates_three_bytes_per_pixel() {
        let frame = Frame::new(4, 3);
        assert_eq!(frame.pixels().len(), 4 * 3 * 3);
        assert!(frame.pixels().iter().all(|&byte| byte == 0));
    }

    #[test]
    fn rejects_pixel_buffer_of_wrong_size() {
        let err = Frame::from_rgb(2, 2, vec![0; 11]).unwrap_err();
        assert!(format!("{err}").contains("帧缓冲"));
    }

    #[test]
    fn accepts_pixel_buffer_of_exact_size() {
        let frame = Frame::from_rgb(2, 2, vec![7; 12]).unwrap();
        assert_eq!(frame.width(), 2);
        assert_eq!(frame.height(), 2);
        assert!(frame.pixels().iter().all(|&byte| byte == 7));
    }

    #[test]
    fn exposes_mutable_pixels_for_compositing() {
        let mut frame = Frame::new(1, 1);
        frame.pixels_mut()[0] = 255;
        assert_eq!(frame.pixels()[0], 255);
    }
}
