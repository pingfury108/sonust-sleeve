//! The bytes a fixture server serves: a WAV tone the phone can actually
//! decode and play, and a PNG cover it can actually draw.
//!
//! Both are generated rather than stored: no binary asset enters the
//! repository, and the audio is written so a listener can hear that playback
//! is real (a quiet chord, a soft attack and release, a tick every second).

/// The sample rate of the generated audio.
pub const RATE: u32 = 22_050;

/// A mono 16-bit WAV of `secs` seconds.
pub fn wav(secs: u32) -> Vec<u8> {
    let pcm = tone(secs);
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // the fmt chunk's size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // bytes per second
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());

    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// The samples `secs` seconds of the tone are: a held fifth, quiet enough to
/// listen to and distinct enough to hear that the stream is really playing,
/// with a tick once a second so a moving position is audible as well as
/// visible.
fn tone(secs: u32) -> Vec<i16> {
    let samples = (RATE * secs) as usize;
    let mut pcm = Vec::with_capacity(samples);
    for i in 0..samples {
        let t = i as f32 / RATE as f32;
        let chord = (t * 220.0 * TAU).sin() * 0.18 + (t * 330.0 * TAU).sin() * 0.10;
        let tick = if t.fract() < 0.02 {
            (t * 1320.0 * TAU).sin() * 0.12
        } else {
            0.0
        };
        let envelope = fade(t, secs);
        pcm.push(((chord + tick) * envelope * 32_000.0) as i16);
    }
    pcm
}

const TAU: f32 = std::f32::consts::TAU;

/// A short fade at both ends, so the tone starts and stops without a click.
fn fade(t: f32, secs: u32) -> f32 {
    const FADE: f32 = 0.25;
    let total = secs as f32;
    let rise = (t / FADE).min(1.0);
    let fall = ((total - t) / FADE).clamp(0.0, 1.0);
    rise * fall
}

/// The samples a FLAC frame of a fixed blocksize holds: 4096 is one of the
/// sizes the format's own 4-bit code names.
const FLAC_BLOCK: usize = 4096;

/// A mono 16-bit FLAC of `secs` seconds — the same tone as [`wav`], in the
/// format a server answers with when it has no MP3 mirror for a track.
///
/// Written out rather than stored, like everything else here. The frames are
/// `VERBATIM` subframes: a real, valid FLAC stream, uncompressed, which is
/// enough to make a player decode it and still costs the repository no asset.
pub fn flac(secs: u32) -> Vec<u8> {
    let pcm = tone(secs);
    let total = pcm.len() as u64;
    let mut out = Vec::with_capacity(42 + pcm.len() * 2);

    out.extend_from_slice(b"fLaC");
    // One metadata block: STREAMINFO, the last one, 34 bytes.
    out.extend_from_slice(&[0x80, 0, 0, 34]);

    // Both block sizes are the stream's own: the frames are a fixed size, and
    // only the last one is shorter, as a fixed-blocksize stream's is.
    let mut info = Bits::new();
    info.push(FLAC_BLOCK as u32, 16);
    info.push(FLAC_BLOCK as u32, 16);
    info.push(0, 24); // smallest frame, left unknown
    info.push(0, 24); // largest frame, left unknown
    info.push(RATE, 20);
    info.push(0, 3); // one channel
    info.push(15, 5); // 16 bits a sample
    // The total number of samples: 36 bits, the highest of them first.
    info.push(((total >> 32) & 0xF) as u32, 4);
    info.push((total & 0xFFFF_FFFF) as u32, 32);
    for _ in 0..4 {
        info.push(0, 32); // the MD5 of the audio, left unknown
    }
    info.align();
    debug_assert_eq!(info.bytes.len(), 34);
    out.extend_from_slice(&info.bytes);

    let mut number = 0u64;
    let mut at = 0usize;
    while at < pcm.len() {
        let n = FLAC_BLOCK.min(pcm.len() - at);
        frame(&mut out, number, &pcm[at..at + n], n == FLAC_BLOCK);
        number += 1;
        at += n;
    }
    out
}

/// One FLAC frame of `samples` mono 16-bit samples.
fn frame(out: &mut Vec<u8>, number: u64, samples: &[i16], full: bool) {
    let mut head = Bits::new();
    head.push(0b1111_1111_1111_10, 14); // the sync code
    head.push(0, 1); // reserved
    head.push(0, 1); // fixed blocksize, so the number below is a frame number
    // 1100 is 4096; a short last frame names its own size in 16 bits.
    head.push(if full { 0b1100 } else { 0b0111 }, 4);
    head.push(0b0000, 4); // sample rate from the stream info
    head.push(0b0000, 4); // one channel, independent
    head.push(0b100, 3); // 16 bits a sample
    head.push(0, 1); // reserved
    for byte in coded_number(number) {
        head.push(u32::from(byte), 8);
    }
    if !full {
        head.push(samples.len() as u32 - 1, 16);
    }
    head.align();
    let mut header = head.bytes;
    header.push(crc8(&header));
    out.extend_from_slice(&header);

    // The subframe: verbatim, 16 bits a sample, no wasted bits.
    let mut body = Bits::new();
    body.push(0, 1); // zero padding
    body.push(0b000001, 6); // VERBATIM
    body.push(0, 1); // no wasted bits
    for sample in samples {
        body.push(u32::from(*sample as u16), 16);
    }
    body.align();
    let body = body.bytes;
    out.extend_from_slice(&body);

    let at = out.len() - header.len() - body.len();
    let crc = crc16(&out[at..]);
    out.push((crc >> 8) as u8);
    out.push((crc & 0xFF) as u8);
}

/// A byte-aligned, most-significant-bit-first bit writer.
struct Bits {
    bytes: Vec<u8>,
    current: u8,
    bits: u8,
}

impl Bits {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            current: 0,
            bits: 0,
        }
    }

    /// Writes the low `count` bits of `value`, the highest of them first.
    fn push(&mut self, value: u32, count: u32) {
        for at in (0..count).rev() {
            let bit = ((value >> at) & 1) as u8;
            self.current = (self.current << 1) | bit;
            self.bits += 1;
            if self.bits == 8 {
                self.bytes.push(self.current);
                self.current = 0;
                self.bits = 0;
            }
        }
    }

    /// Pads with zero bits to the next whole byte.
    fn align(&mut self) {
        if self.bits != 0 {
            self.bytes.push(self.current << (8 - self.bits));
            self.current = 0;
            self.bits = 0;
        }
    }
}

/// A frame number as FLAC writes it: UTF-8's own variable-length code, which
/// goes one byte further than UTF-8 does.
fn coded_number(value: u64) -> Vec<u8> {
    if value < 0x80 {
        return vec![value as u8];
    }
    for length in 2..=7usize {
        let payload = 5 * length + 1;
        if value < (1u64 << payload) {
            let mut out = vec![0u8; length];
            let mut left = value;
            for at in (1..length).rev() {
                out[at] = 0x80 | (left & 0x3F) as u8;
                left >>= 6;
            }
            let lead = ((!0u16) << (8 - length)) as u8;
            out[0] = lead | (left as u8);
            return out;
        }
    }
    vec![0xFE, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80]
}

/// The 8-bit CRC a FLAC frame header ends with (polynomial 0x07, no
/// reflection, no final exclusive-or).
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for byte in bytes {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The 16-bit CRC a FLAC frame ends with (polynomial 0x8005, no reflection,
/// no initial value, no final exclusive-or).
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// A `size`×`size` RGBA PNG: the sleeve placeholder, drawn rather than
/// shipped.
pub fn png(size: u32, seed: u32) -> Vec<u8> {
    let size = size.clamp(8, 1024);
    let (r, g, b) = palette(seed);
    let mut raw = Vec::with_capacity((size * (size * 4 + 1)) as usize);
    for y in 0..size {
        // Each row: the filter byte (0, none), then RGBA pixels.
        raw.push(0);
        for x in 0..size {
            // A soft diagonal sheen, so the image is clearly not a flat fill.
            let sheen = ((x + y) as f32 / (2 * size) as f32 * 0.22).min(0.22);
            let (r, g, b) = (
                (r as f32 + sheen * 255.0) as u8,
                (g as f32 + sheen * 255.0) as u8,
                (b as f32 + sheen * 255.0) as u8,
            );
            raw.extend_from_slice(&[r, g, b, 255]);
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut header = Vec::new();
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    chunk(&mut out, *b"IHDR", &header);

    // zlib's own framing around deflate's "stored" blocks: no compression,
    // which a 256-pixel cover does not need and which keeps this file short.
    let mut zlib = vec![0x78, 0x01];
    for (index, block) in raw.chunks(65_535).enumerate() {
        let last = (index + 1) * 65_535 >= raw.len();
        zlib.push(u8::from(last));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    chunk(&mut out, *b"IDAT", &zlib);
    chunk(&mut out, *b"IEND", &[]);
    out
}

/// A palette entry for `seed`: dark, saturated enough to read as artwork.
fn palette(seed: u32) -> (u8, u8, u8) {
    let hue = (seed as f32 * 0.618_034).fract();
    let (r, g, b) = hsv(hue, 0.42, 0.34);
    (r, g, b)
}

fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match (i as i32) % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(&kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_of_n_seconds_is_a_whole_number_of_samples() {
        let bytes = wav(2);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + (RATE * 2 * 2) as usize);
        // The data chunk's length agrees with the file.
        let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        assert_eq!(data_len as usize, bytes.len() - 44);
    }

    #[test]
    fn a_wav_is_not_silence_and_does_not_clip() {
        let bytes = wav(1);
        let samples: Vec<i16> = bytes[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 2000, "the tone is audible: {peak}");
        assert!(peak < 32000, "and it does not clip: {peak}");
        // The ends are faded, so playback starts without a click.
        assert!(samples[0].unsigned_abs() < 200);
        assert!(samples[samples.len() - 1].unsigned_abs() < 200);
    }

    #[test]
    fn a_png_has_the_signature_and_the_chunks_a_decoder_expects() {
        let bytes = png(64, 3);
        assert_eq!(
            &bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
        // IHDR first, IEND last.
        assert_eq!(&bytes[12..16], b"IHDR");
        assert_eq!(&bytes[16..20], &64u32.to_be_bytes());
        assert_eq!(&bytes[20..24], &64u32.to_be_bytes());
        assert_eq!(&bytes[bytes.len() - 8..bytes.len() - 4], b"IEND");
        // The IHDR's CRC is the one the format prescribes.
        let crc = u32::from_be_bytes(bytes[29..33].try_into().unwrap());
        assert_eq!(crc, crc32(&bytes[12..29]));
    }

    #[test]
    fn the_crc_and_the_adler_match_their_reference_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"123456789"), 0x091E_01DE);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }

    #[test]
    fn the_cover_palette_is_dark_but_not_black() {
        for seed in 0..40 {
            let (r, g, b) = palette(seed);
            let peak = r.max(g).max(b);
            assert!(peak > 40, "seed {seed}: {r},{g},{b}");
            assert!(peak < 200, "seed {seed}: {r},{g},{b}");
        }
    }
}
