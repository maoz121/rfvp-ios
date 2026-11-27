//! Per-frame ASS masks rendered locally from a game's original subtitle library.
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use anyhow::{ensure, Context, Result};
use flate2::read::ZlibDecoder;

struct Mask {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    color: [u8; 4],
    offset: usize,
}

pub(super) struct AssFrames {
    source: BufReader<ZlibDecoder<File>>,
    width: usize,
    height: usize,
    frames_remaining: u32,
    masks: Vec<Mask>,
    coverage: Vec<u8>,
}

impl AssFrames {
    pub(super) fn open(movie: &Path, width: u32, height: u32) -> Result<Option<Self>> {
        let path = movie.with_extension("assframes");
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        let mut source = BufReader::new(ZlibDecoder::new(file));
        let mut magic = [0; 8];
        source.read_exact(&mut magic)?;
        ensure!(&magic == b"RFASS001", "invalid caption stream header");
        ensure!(
            read_u32(&mut source)? == width && read_u32(&mut source)? == height,
            "caption stream resolution differs from the video canvas"
        );
        let frames_remaining = read_u32(&mut source)?;
        ensure!(frames_remaining > 0, "empty caption stream");
        Ok(Some(Self {
            source,
            width: width as usize,
            height: height as usize,
            frames_remaining,
            masks: Vec::new(),
            coverage: Vec::new(),
        }))
    }

    pub(super) fn draw(&mut self, pts: u32, rgba: &mut [u8]) -> Result<()> {
        ensure!(self.frames_remaining > 0, "caption stream ended before video");
        ensure!(read_u32(&mut self.source)? == pts, "caption stream timestamp differs from video");
        ensure!(rgba.len() == self.width * self.height * 4, "invalid RGBA frame");
        let count = read_u32(&mut self.source)?;
        ensure!(count <= 4096, "too many caption masks in one frame");
        self.masks.clear();
        self.coverage.clear();
        for _ in 0..count {
            let x = read_u32(&mut self.source)? as usize;
            let y = read_u32(&mut self.source)? as usize;
            let width = read_u32(&mut self.source)? as usize;
            let height = read_u32(&mut self.source)? as usize;
            let color = read_u32(&mut self.source)?.to_be_bytes();
            ensure!(
                width > 0 && height > 0 && x <= self.width && y <= self.height
                    && width <= self.width - x && height <= self.height - y,
                "caption mask is outside video canvas"
            );
            let offset = self.coverage.len();
            let end = offset + width * height;
            ensure!(end <= rgba.len() * 4, "caption masks exceed frame limit");
            self.coverage.resize(end, 0);
            self.source.read_exact(&mut self.coverage[offset..end])?;
            self.masks.push(Mask { x, y, width, height, color, offset });
        }
        for mask in &self.masks {
            let opacity = 255 - u32::from(mask.color[3]);
            for row in 0..mask.height {
                let start = ((mask.y + row) * self.width + mask.x) * 4;
                let pixels = rgba[start..start + mask.width * 4].chunks_exact_mut(4);
                let offset = mask.offset + row * mask.width;
                for (pixel, coverage) in pixels.zip(&self.coverage[offset..offset + mask.width]) {
                    let alpha = (opacity * u32::from(*coverage) + 127) / 255;
                    for (component, source) in pixel.iter_mut().zip(mask.color[..3].iter().copied()) {
                        *component = ((u32::from(*component) * (255 - alpha)
                            + u32::from(source) * alpha + 127) / 255) as u8;
                    }
                }
            }
        }
        self.frames_remaining -= 1;
        Ok(())
    }
}

fn read_u32(source: &mut impl Read) -> std::io::Result<u32> {
    let mut bytes = [0; 4];
    source.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}
