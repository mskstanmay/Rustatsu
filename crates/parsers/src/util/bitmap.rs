//! Image redrawing for sources that shuffle their pages. Port of `bitmap/Bitmap.kt` and of
//! `MangaLoaderContext.redrawImageResponse`.

use image::{GenericImageView, ImageReader, RgbImage, codecs::jpeg::JpegEncoder, imageops};

use crate::{Error, Result};

/// Decoded images above this size are refused, so a broken file cannot exhaust memory.
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }
}

pub struct Bitmap(RgbImage);

impl Bitmap {
    pub fn new(width: u32, height: u32) -> Self {
        Self(RgbImage::new(width, height))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| Error::Image(e.to_string()))?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MAX_ALLOC);
        reader.limits(limits);
        let image = reader.decode().map_err(|e| Error::Image(e.to_string()))?;
        Ok(Self(image.into_rgb8()))
    }

    pub fn to_jpeg(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 95)
            .encode_image(&self.0)
            .map_err(|e| Error::Image(e.to_string()))?;
        Ok(out)
    }

    pub fn width(&self) -> u32 {
        self.0.width()
    }

    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// Copies `src` of `source` to `(x, y)`. Parts outside either image are skipped.
    pub fn draw(&mut self, source: &Bitmap, src: Rect, x: u32, y: u32) {
        let part = imageops::crop_imm(&source.0, src.x, src.y, src.width, src.height);
        imageops::replace(&mut self.0, &*part, x.into(), y.into());
    }

    /// Port of `drawBitmap(source, src, dst)`: stretches the part when the sizes differ.
    pub fn draw_scaled(&mut self, source: &Bitmap, src: Rect, dst: Rect) {
        if (src.width, src.height) == (dst.width, dst.height) {
            return self.draw(source, src, dst.x, dst.y);
        }
        // Never larger than the image itself, whatever size the website asks for.
        let (width, height) = (dst.width.min(self.width()), dst.height.min(self.height()));
        let part = imageops::crop_imm(&source.0, src.x, src.y, src.width, src.height);
        if width == 0 || height == 0 || part.width() == 0 || part.height() == 0 {
            return;
        }
        let part = imageops::resize(&*part, width, height, imageops::FilterType::Triangle);
        imageops::replace(&mut self.0, &part, dst.x.into(), dst.y.into());
    }
}

/// Decodes an image, lets `f` rearrange it and encodes the result as JPEG.
pub fn redraw(bytes: &[u8], f: impl FnOnce(&Bitmap) -> Result<Bitmap>) -> Result<Vec<u8>> {
    f(&Bitmap::decode(bytes)?)?.to_jpeg()
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A PNG of horizontal bands, one colour value per `(height, value)` pair.
    pub fn bands(width: u32, bands: &[(u32, u8)]) -> Vec<u8> {
        let mut image = RgbImage::new(width, bands.iter().map(|b| b.0).sum());
        let mut y = 0;
        for &(height, value) in bands {
            for row in y..y + height {
                (0..width).for_each(|x| image.put_pixel(x, row, image::Rgb([value; 3])));
            }
            y += height;
        }
        let mut out = std::io::Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// The colour in the middle of a band; JPEG shifts values slightly.
    pub fn value_at(image: &Bitmap, x: u32, y: u32) -> u8 {
        image.0.get_pixel(x, y).0[0].saturating_add(2) / 5 * 5
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    #[test]
    fn redraws_parts_of_an_image() {
        let swapped = redraw(&bands(16, &[(16, 50), (16, 200)]), |image| {
            let mut out = Bitmap::new(image.width(), image.height());
            out.draw(image, Rect::new(0, 0, 16, 16), 0, 16);
            // Reaches past the edge; only the part inside is copied.
            out.draw(image, Rect::new(0, 16, 16, 99), 0, 0);
            Ok(out)
        })
        .unwrap();
        let mut image = Bitmap::decode(&swapped).unwrap();
        assert_eq!((image.width(), image.height()), (16, 32));
        assert_eq!((value_at(&image, 8, 4), value_at(&image, 8, 28)), (200, 50));
        assert!(Bitmap::decode(b"<html>").is_err());

        let part = Bitmap::decode(&bands(4, &[(4, 100)])).unwrap();
        image.draw_scaled(&part, Rect::new(0, 0, 4, 4), Rect::new(0, 0, 16, 8));
        assert_eq!((value_at(&image, 8, 4), value_at(&image, 8, 12)), (100, 200));
        image.draw_scaled(&part, Rect::new(9, 9, 4, 4), Rect::new(0, 0, 8, 8));
    }
}
