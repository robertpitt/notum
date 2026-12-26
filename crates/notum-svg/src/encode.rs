//! Encode RGBA pages with the same scanlines and zlib stream as png's
//! NoFilter encoder, without calling the compressor twice per row.
use super::{Pixmap, Result};
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;

pub(super) fn encode(pix: Pixmap) -> Result<Vec<u8>> {
    let (width, height) = (pix.width(), pix.height());
    // White paper usually leaves the RGBA bytes ready for PNG.
    let alpha = pix.pixels().iter().fold(255, |a, p| a & p.alpha());
    let rgba = if alpha == 255 {
        pix.take()
    } else {
        pix.take_demultiplied()
    };
    let compressed = scanlines(&rgba, width as usize * 4, height as usize)?;
    // Signature, IHDR, one IDAT header and checksum, and IEND.
    let mut out = Vec::with_capacity(compressed.len() + 57);
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    for chunk in compressed.chunks(i32::MAX as usize) {
        writer.write_chunk(png::chunk::IDAT, chunk)?;
    }
    writer.finish()?;
    Ok(out)
}

fn scanlines(rgba: &[u8], stride: usize, height: usize) -> std::io::Result<Vec<u8>> {
    // The first byte of every row stays zero (NoFilter) throughout reuse.
    // Bound scratch to 64 KiB or a single row on unusually wide pages.
    let row = stride + 1;
    let rows = (64 * 1024 / row).clamp(1, height);
    let mut batch = vec![0; row * rows];
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::new(2));
    for src in rgba.chunks(stride * rows) {
        for (line, dst) in src.chunks_exact(stride).zip(batch.chunks_exact_mut(row)) {
            dst[1..].copy_from_slice(line);
        }
        let used = src.len() / stride * row;
        zlib.write_all(&batch[..used])?;
    }
    zlib.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batched_png_matches_unfiltered_rgba_bytes() -> Result<()> {
        // Include a partial final batch, a row wider than the scratch
        // budget and both opaque and translucent pixels.
        for (w, h, opaque) in [
            (1, 1, true),
            (213, 157, true),
            (257, 258, false),
            (16_384, 2, false),
        ] {
            let mut pix = Pixmap::new(w, h).unwrap();
            let mut seed = 37u32;
            for p in pix.pixels_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let [r, g, b, a] = seed.to_be_bytes();
                *p = resvg::tiny_skia::ColorU8::from_rgba(r, g, b, if opaque { 255 } else { a })
                    .premultiply();
            }
            let mut expected = Vec::new();
            let mut encoder = png::Encoder::new(&mut expected, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_filter(png::Filter::NoFilter);
            encoder.set_deflate_compression(png::DeflateCompression::Level(2));
            encoder
                .write_header()?
                .write_image_data(&pix.clone().take_demultiplied())?;
            assert!(encode(pix)? == expected, "PNG mismatch for {w}x{h}");
        }
        Ok(())
    }
}
