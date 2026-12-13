//! Accept a bounded, static PNG and store only its re-encoded pixels.
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::Cursor;

const PREFIX: &str = "data:image/png;base64,";
const MAX_BYTES: usize = 32 * 1024;
const SIZE: u32 = 64;

// The decoder can stop at the first image or ignore ancillary chunks. Check
// framing up front so APNG chunks and bytes after IEND cannot slip through.
fn static_image(bytes: &[u8]) -> Option<()> {
    let mut chunks = bytes.get(8..)?;
    loop {
        let len = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
        let name = chunks.get(4..8)?;
        chunks = chunks.get(len.checked_add(12)?..)?;
        match name {
            b"acTL" | b"fcTL" | b"fdAT" => return None,
            b"IEND" => return (len == 0 && chunks.is_empty()).then_some(()),
            _ => {}
        }
    }
}

pub(super) fn normalize(url: &str) -> Option<String> {
    let encoded = url.strip_prefix(PREFIX)?;
    if encoded.len() > MAX_BYTES.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    static_image(&bytes)?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = png::Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    if decoder.read_header_info().ok()?.size() != (SIZE, SIZE) {
        return None;
    }
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;

    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, SIZE, SIZE);
    encoder.set_color(frame.color_type);
    encoder.set_depth(frame.bit_depth);
    let mut writer = encoder.write_header().ok()?;
    writer
        .write_image_data(&pixels[..frame.buffer_size()])
        .ok()?;
    writer.finish().ok()?;
    Some(format!("{PREFIX}{}", STANDARD.encode(output)))
}
