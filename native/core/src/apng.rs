//! Animated PNG. The `png` crate reads the frames and this puts them together.
//! The `image` crate can do that too, but it gets some valid files wrong:
//! interlaced ones whose frames are parts of the picture, frames to be undone
//! after one that is to be cleared, and 16-bit ones, which it refuses.

use image::error::{DecodingError, ImageFormatHint};
use image::metadata::Orientation;
use image::{ColorType, Delay, Frame, ImageError, ImageFormat, ImageResult, Limits, Pixel, Rgba, RgbaImage};
use png::{BlendOp, DisposeOp, FrameControl, Transformations};
use std::io::{BufRead, Seek};

/// The frames of a file as whole pictures. After one that can't be decoded
/// there are no more.
pub struct Apng<R: BufRead + Seek> {
    reader: png::Reader<R>,
    remaining: u32,
    /// What is shown now, with the frame before still on it.
    canvas: RgbaImage,
    /// What to do about that one before the next is drawn.
    undo: Undo,
    /// Room for a frame's pixels.
    pixels: Vec<u8>,
}

enum Undo {
    Nothing,
    Clear(FrameControl),
    /// Put back what was there before it.
    Restore(FrameControl, RgbaImage),
}

/// None for a still, and for an animation too large to play, which can be shown
/// as one.
pub fn open<R: BufRead + Seek>(file: R) -> ImageResult<Option<Apng<R>>> {
    let mut decoder = png::Decoder::new(file);
    // To grey or RGB, both with alpha.
    decoder.set_transformations(Transformations::ALPHA | Transformations::STRIP_16);
    let reader = decoder.read_info().map_err(error)?;
    let info = reader.info();
    let Some(animation) = info.animation_control else {
        return Ok(None);
    };
    let (width, height) = info.size();
    // The canvas, what is restored on it, and a frame.
    let mut limits = Limits::default();
    for _ in 0..3 {
        if limits.reserve_buffer(width, height, ColorType::Rgba8).is_err() {
            return Ok(None);
        }
    }
    Ok(Some(Apng {
        remaining: animation.num_frames,
        canvas: RgbaImage::new(width, height),
        undo: Undo::Nothing,
        pixels: vec![0; reader.output_buffer_size().unwrap_or(0)],
        reader,
    }))
}

impl<R: BufRead + Seek> Apng<R> {
    pub fn orientation(&self) -> Orientation {
        let exif = self.reader.info().exif_metadata.as_deref();
        exif.and_then(Orientation::from_exif_chunk).unwrap_or(Orientation::NoTransforms)
    }

    pub fn icc_profile(&self) -> Option<&[u8]> {
        self.reader.info().icc_profile.as_deref()
    }

    fn draw_next(&mut self) -> ImageResult<Frame> {
        // The file's still, where it isn't the first frame too.
        if self.reader.info().frame_control.is_none() {
            self.reader.next_frame_info().map_err(error)?;
        }
        let read = self.reader.next_frame(&mut self.pixels).map_err(error)?;
        let info = self.reader.info();
        let frame = *info.frame_control().expect("every frame after the still has one");
        let samples = read.color_type.samples();
        // The rows of interlaced frames are as far apart as the picture's.
        let across = if info.interlaced { info.width } else { frame.width };
        let rows = self.pixels.chunks_exact(across as usize * samples).take(frame.height as usize);

        match std::mem::replace(&mut self.undo, Undo::Nothing) {
            Undo::Nothing => {}
            Undo::Clear(area) => {
                for y in 0..area.height {
                    for x in 0..area.width {
                        self.canvas.put_pixel(area.x_offset + x, area.y_offset + y, Rgba([0; 4]));
                    }
                }
            }
            Undo::Restore(area, before) => {
                image::imageops::replace(&mut self.canvas, &before, area.x_offset.into(), area.y_offset.into());
            }
        }
        self.undo = match frame.dispose_op {
            DisposeOp::None => Undo::Nothing,
            DisposeOp::Background => Undo::Clear(frame),
            DisposeOp::Previous => {
                let area = image::imageops::crop_imm(&self.canvas, frame.x_offset, frame.y_offset, frame.width, frame.height);
                Undo::Restore(frame, area.to_image())
            }
        };
        for (y, row) in (frame.y_offset..).zip(rows) {
            for (x, pixel) in (frame.x_offset..frame.x_offset + frame.width).zip(row.chunks_exact(samples)) {
                let pixel = match *pixel {
                    [grey, alpha] => Rgba([grey, grey, grey, alpha]),
                    [red, green, blue, alpha] => Rgba([red, green, blue, alpha]),
                    _ => unreachable!("the reader was asked for alpha"),
                };
                match frame.blend_op {
                    BlendOp::Source => self.canvas.put_pixel(x, y, pixel),
                    BlendOp::Over => self.canvas.get_pixel_mut(x, y).blend(&pixel),
                }
            }
        }
        // In seconds, and of 100 where the file says 0.
        let parts = if frame.delay_den == 0 { 100 } else { frame.delay_den };
        let delay = Delay::from_numer_denom_ms(u32::from(frame.delay_num) * 1000, parts.into());
        Ok(Frame::from_parts(self.canvas.clone(), 0, 0, delay))
    }
}

impl<R: BufRead + Seek> Iterator for Apng<R> {
    type Item = ImageResult<Frame>;

    fn next(&mut self) -> Option<ImageResult<Frame>> {
        self.remaining = self.remaining.checked_sub(1)?;
        let frame = self.draw_next();
        if frame.is_err() {
            self.remaining = 0;
        }
        Some(frame)
    }
}

fn error(error: png::DecodingError) -> ImageError {
    match error {
        png::DecodingError::IoError(error) => ImageError::IoError(error),
        error => ImageError::Decoding(DecodingError::new(ImageFormatHint::Exact(ImageFormat::Png), error)),
    }
}
