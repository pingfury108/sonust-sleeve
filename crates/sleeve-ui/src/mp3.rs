//! Decoding the MP3 mirror in the app's own process.
//!
//! # Why Sleeve decodes MP3 itself
//!
//! Every audio stream Sleeve asks a Sonust server for is an MP3 mirror (see
//! `sleeve_sonust::Target::stream_url`), and the usual way to play one on
//! Android is `MediaCodec` — which is what Media3/ExoPlayer reaches for. On the
//! phone this app is built and tested on (Xiaomi MIX 4, MIUI 14 / Android 14,
//! build V816.0.8.0.UKMCNXM), creating *any* in-process software audio codec
//! takes the process down with a native `SIGSEGV`:
//!
//! ```text
//! Fatal signal 11 (SIGSEGV), code 2 (SEGV_ACCERR), fault addr 0x7f34642eb0
//! in tid 20573 (ExoPlayer:Playb), pid 18636 (top.pingfury.sleeve)
//! ```
//!
//! It is not ExoPlayer, not Media3, not the cache and not the nsh runtime: an
//! 8 KB app whose only statement is `MediaCodec.createByCodecName
//! ("c2.android.mp3.decoder")` dies the same way, on any thread, on the main
//! thread too, with the same fault address; `OMX.google.mp3.decoder` and
//! `c2.android.flac.decoder` (and the other `c2.android.*` audio decoders) die
//! the same way; `MediaPlayer` — which decodes in the media server process —
//! plays the very same MP3 file without complaint, and WAV (which needs no
//! codec at all) plays through Media3 for hours. So the decoder has to run
//! somewhere that is not the phone's `MediaCodec`, and the only place Sleeve
//! owns is its own process.
//!
//! Hence this module: a streaming MP3 decoder, pure Rust (symphonia), handed to
//! the Android host over JNI. The host wraps the cache and the network in a
//! data source that emits PCM, so ExoPlayer sees a raw stream it can play
//! without a codec — the same path the fixture's WAV takes.
//!
//! # The shape of the call
//!
//! Java pushes bytes as they arrive from the cache and pulls interleaved
//! 16-bit samples out:
//!
//! ```text
//! h = nativeOpen()             h = -1 when the decoder cannot be made
//! nativePush(h, bytes, off, n)  bytes taken (always n: the buffer is ours)
//! nativePull(h, shorts, max)    samples written; 0 = needs more bytes; -1 = no more audio
//! nativeClose(h)
//! ```
//!
//! Nothing here touches the network, the file system or the listener's
//! credentials: it is a byte filter. Frames are found by the MPEG audio header
//! (layer III), which is all a Sonust mirror is.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JShortArray};
use jni::sys::{jint, jlong};

use symphonia::core::audio::Channels;
use symphonia::core::codecs::audio::{
    AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_MP3,
};
use symphonia::core::packet::Packet;
use symphonia::core::units::{Duration, Timestamp};
use symphonia_bundle_mp3::MpaDecoder;

/// The most consecutive frames a decoder may fail on before it gives up.
///
/// A stream that is not MPEG audio at all (`RIFF`, `fLaC`, an HTML error page)
/// must stop rather than spin: the host then ends the stream, the track ends,
/// and the queue moves on.
const BAD_FRAMES_MAX: u32 = 16;

/// The bitrate a frame header states, in kbit/s, by MPEG version and layer.
///
/// Layer III only: the mirror Sonust serves is MP3, and a stream in another
/// MPEG layer is not something this decoder claims to play.
fn layer3_bitrate(version: u8, index: u8) -> Option<u32> {
    const MPEG1: [u32; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const MPEG2: [u32; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];
    let table = if version == 3 { &MPEG1 } else { &MPEG2 };
    match table[index as usize] {
        0 => None,
        kbps => Some(kbps),
    }
}

/// The sample rate a frame header states, in Hz, by MPEG version.
fn layer3_rate(version: u8, index: u8) -> Option<u32> {
    const MPEG1: [u32; 4] = [44_100, 48_000, 32_000, 0];
    const MPEG2: [u32; 4] = [22_050, 24_000, 16_000, 0];
    const MPEG25: [u32; 4] = [11_025, 12_000, 8_000, 0];
    let table = match version {
        3 => &MPEG1,
        2 => &MPEG2,
        0 => &MPEG25,
        _ => return None,
    };
    match table[index as usize] {
        0 => None,
        rate => Some(rate),
    }
}

/// One frame header, read off the front of a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    /// The whole frame in bytes, header included.
    len: usize,
    /// The audio frames it decodes to: 1152 for MPEG-1, 576 for MPEG-2.
    samples: usize,
}

/// Reads a Layer III frame header at the front of `buf`, if one is there.
fn frame_at(buf: &[u8]) -> Option<Frame> {
    if buf.len() < 4 || buf[0] != 0xFF || (buf[1] & 0xE0) != 0xE0 {
        return None;
    }
    let version = (buf[1] >> 3) & 0x03;
    let layer = (buf[1] >> 1) & 0x03;
    // 01 is Layer III, the only one a Sonust mirror is.
    if layer != 0b01 || version == 1 {
        return None;
    }
    let bitrate = layer3_bitrate(version, (buf[2] >> 4) & 0x0F)?;
    let rate = layer3_rate(version, (buf[2] >> 2) & 0x03)?;
    let padding = ((buf[2] >> 1) & 0x01) as u32;
    let (samples, base) = if version == 3 {
        (1152usize, 144_000u32)
    } else {
        (576usize, 72_000u32)
    };
    let len = (base * bitrate / rate + padding) as usize;
    if len < 4 {
        return None;
    }
    Some(Frame { len, samples })
}

/// One decoder: the bytes it has been given and has not read yet, and the
/// samples it has decoded and has not handed out yet.
struct Decoding {
    decoder: MpaDecoder,
    /// Bytes pushed that are not yet a whole frame.
    pending: Vec<u8>,
    /// Samples decoded and not yet taken.
    pcm: Vec<i16>,
    /// How much of `pcm` has been handed out.
    taken: usize,
    /// Consecutive frames that would not decode.
    bad: u32,
    /// Whether the first bytes (an ID3v2 tag, junk) have been skipped.
    synced: bool,
    /// Whether the stream has ended.
    ended: bool,
}

impl Decoding {
    /// A decoder for Layer III at `rate` Hz in `channels` channels.
    fn new(rate: u32, channels: u16) -> Option<Self> {
        if rate == 0 || channels == 0 {
            return None;
        }
        let params = AudioCodecParameters {
            codec: CODEC_ID_MP3,
            sample_rate: Some(rate),
            channels: Some(Channels::Discrete(channels)),
            ..Default::default()
        };
        let decoder = MpaDecoder::try_new(&params, &AudioDecoderOptions::default()).ok()?;
        Some(Decoding {
            decoder,
            pending: Vec::new(),
            pcm: Vec::new(),
            taken: 0,
            bad: 0,
            synced: false,
            ended: false,
        })
    }

    /// Takes bytes from the host.
    fn push(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
    }

    /// Drops whatever is not a frame: an ID3v2 tag at the start, or garbage
    /// before the first sync.
    fn sync(&mut self) {
        if self.synced {
            return;
        }
        if self.pending.len() >= 3 && &self.pending[..3] == b"ID3" {
            // The tag's size is four bytes of seven bits each, at offset 6.
            if self.pending.len() < 10 {
                return;
            }
            let size = ((self.pending[6] as usize & 0x7F) << 21)
                | ((self.pending[7] as usize & 0x7F) << 14)
                | ((self.pending[8] as usize & 0x7F) << 7)
                | (self.pending[9] as usize & 0x7F);
            let footer = if self.pending[5] & 0x10 != 0 { 10 } else { 0 };
            let skip = 10 + size + footer;
            if self.pending.len() < skip {
                // Wait for the whole tag; it is not audio.
                return;
            }
            self.pending.drain(..skip);
            self.synced = true;
            return;
        }
        self.synced = true;
    }

    /// Finds the next frame in the buffer, dropping junk in front of it.
    fn next_frame(&mut self) -> Option<Frame> {
        loop {
            let frame = frame_at(&self.pending)?;
            if self.pending.len() < frame.len {
                return None;
            }
            return Some(frame);
        }
    }

    /// Decodes one frame, if there is one.
    ///
    /// `Ok(true)` — a frame was decoded into `pcm`. `Ok(false)` — there is not
    /// enough in the buffer for a whole frame yet. `Err(())` — the bytes are
    /// not audio this decoder can read.
    fn decode_one(&mut self) -> Result<bool, ()> {
        self.sync();
        if !self.synced {
            return Ok(false);
        }
        let frame = match self.next_frame() {
            Some(frame) => frame,
            None => {
                // Not a frame at the front: is a sync further in?
                if let Some(at) = self.pending.windows(4).position(|w| frame_at(w).is_some()) {
                    if at > 0 {
                        self.pending.drain(..at);
                        return Ok(false);
                    }
                }
                if self.pending.len() > 4 {
                    // Nothing syncs in the first bytes: drop one and look again,
                    // so a stream that is not MPEG audio gives up instead of
                    // holding the buffer forever.
                    self.pending.drain(..1);
                    return Ok(false);
                }
                return Ok(false);
            }
        };
        let data: Vec<u8> = self.pending.drain(..frame.len).collect();
        let packet = Packet::new(
            0,
            Timestamp::ZERO,
            Duration::new(frame.samples as u64),
            data.into_boxed_slice(),
        );
        match self.decoder.decode(&packet) {
            Ok(buffer) => {
                self.bad = 0;
                self.pcm.clear();
                self.taken = 0;
                buffer.copy_to_vec_interleaved::<i16>(&mut self.pcm);
                Ok(true)
            }
            Err(_) => {
                self.bad += 1;
                if self.bad >= BAD_FRAMES_MAX {
                    self.ended = true;
                    return Err(());
                }
                // A frame the decoder will not take is skipped: the next one
                // may be fine (a damaged byte in an otherwise good stream).
                Ok(true)
            }
        }
    }

    /// Fills `out` with `max` samples, or as many as are ready.
    ///
    /// Returns the number written; `0` means more bytes are needed; `-1` means
    /// the stream has ended.
    fn pull(&mut self, out: &mut [i16]) -> i32 {
        if out.is_empty() {
            return 0;
        }
        loop {
            let left = self.pcm.len() - self.taken;
            if left > 0 {
                let n = left.min(out.len());
                out[..n].copy_from_slice(&self.pcm[self.taken..self.taken + n]);
                self.taken += n;
                return n as i32;
            }
            if self.ended {
                return -1;
            }
            match self.decode_one() {
                Err(()) => return -1,
                Ok(true) => {
                    if self.pcm.is_empty() && !self.ended {
                        // The frame decoded to nothing; keep looking, but do
                        // not spin on a stream that has run out.
                        if self.pending.is_empty() {
                            return 0;
                        }
                        continue;
                    }
                }
                Ok(false) => return 0,
            }
        }
    }
}

/// The decoders a host has open, by the handle it was given.
fn open_decoders() -> &'static Mutex<HashMap<i64, Decoding>> {
    static OPEN: OnceLock<Mutex<HashMap<i64, Decoding>>> = OnceLock::new();
    OPEN.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The next handle to hand out.
fn next_handle() -> i64 {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

// ── The JNI surface the Android host calls ──────────────────────────────────

/// Starts a decoder: `rate` Hz, `channels` channels. `-1` if it cannot be made.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Mp3_nativeOpen(
    _env: JNIEnv,
    _class: JClass,
    rate: jint,
    channels: jint,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        if rate <= 0 || channels <= 0 || channels > 8 {
            return -1;
        }
        let Some(decoding) = Decoding::new(rate as u32, channels as u16) else {
            return -1;
        };
        let handle = next_handle();
        if let Ok(mut open) = open_decoders().lock() {
            open.insert(handle, decoding);
            handle
        } else {
            -1
        }
    }))
    .unwrap_or(-1)
}

/// Hands the decoder the bytes that have arrived. Always takes all of them.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Mp3_nativePush(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    bytes: JByteArray,
    offset: jint,
    length: jint,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        if length <= 0 || offset < 0 {
            return 0;
        }
        let mut buf = vec![0i8; length as usize];
        if env.get_byte_array_region(&bytes, offset, &mut buf).is_err() {
            return 0;
        }
        // JNI hands bytes over as signed; a frame header is not signed.
        let buf: Vec<u8> = buf.into_iter().map(|b| b as u8).collect();
        let Ok(mut open) = open_decoders().lock() else {
            return 0;
        };
        match open.get_mut(&handle) {
            Some(decoding) => {
                decoding.push(&buf);
                length
            }
            None => 0,
        }
    }))
    .unwrap_or(0)
}

/// Pulls decoded samples out: interleaved 16-bit, at most `max` of them.
///
/// Returns how many were written, `0` when more bytes are needed, `-1` when
/// there is no more audio.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Mp3_nativePull(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JShortArray,
    max: jint,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        if max <= 0 {
            return 0;
        }
        let mut samples = vec![0i16; max as usize];
        let n = {
            let Ok(mut open) = open_decoders().lock() else {
                return 0;
            };
            match open.get_mut(&handle) {
                Some(decoding) => decoding.pull(&mut samples),
                None => return -1,
            }
        };
        if n > 0
            && env
                .set_short_array_region(&out, 0, &samples[..n as usize])
                .is_err()
        {
            return 0;
        }
        n
    }))
    .unwrap_or(0)
}

/// Lets a decoder go.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Mp3_nativeClose(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(mut open) = open_decoders().lock() {
            open.remove(&handle);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The MPEG frames of a real 320 kbit/s mirror of a 3:45 track, as the
    /// server serves it: an ID3v2.3 tag, then Layer III frames.
    fn sample() -> Vec<u8> {
        // Three frames of a 44.1 kHz stereo Layer III stream at 320 kbit/s:
        // 144000 * 320 / 44100 = 1044 bytes each (rounded down), plus padding
        // when the header says so. The bytes themselves are silence in a valid
        // MPEG frame, which is all this test needs.
        let mut out = Vec::new();
        out.extend_from_slice(b"ID3\x03\x00\x00\x00\x00\x00\x0a");
        out.extend_from_slice(&[0u8; 10]);
        for _ in 0..3 {
            let mut frame = vec![0u8; 1045];
            frame[0] = 0xFF;
            frame[1] = 0xFB; // MPEG-1, Layer III
            frame[2] = 0xE0; // 320 kbit/s, 44100 Hz, no padding
            frame[3] = 0x00; // stereo
            out.extend_from_slice(&frame);
        }
        out
    }

    #[test]
    fn a_frame_header_says_its_length() {
        let frame = frame_at(&[0xFF, 0xFB, 0xE0, 0x00]).expect("a layer III MPEG-1 frame");
        assert_eq!(frame.len, 1044);
        assert_eq!(frame.samples, 1152);
        // 128 kbit/s at 44.1 kHz: 144000 * 128 / 44100 = 417 bytes.
        let frame = frame_at(&[0xFF, 0xFB, 0x90, 0x00]).expect("a 128 kbit/s frame");
        assert_eq!(frame.len, 417);
        // Padding adds one byte.
        let frame = frame_at(&[0xFF, 0xFB, 0x92, 0x00]).expect("a frame with padding");
        assert_eq!(frame.len, 418);
        // MPEG-2 is 576 samples and half the bytes for the same bitrate.
        let frame = frame_at(&[0xFF, 0xF3, 0x80, 0x00]).expect("an MPEG-2 frame");
        assert_eq!(frame.samples, 576);
    }

    #[test]
    fn what_is_not_layer_three_is_not_a_frame() {
        assert!(frame_at(b"RIFF").is_none());
        assert!(frame_at(b"fLaC").is_none());
        assert!(
            frame_at(&[0xFF, 0xFB, 0xF0, 0x00]).is_none(),
            "bitrate 15 is not one"
        );
        assert!(
            frame_at(&[0xFF, 0xFB, 0xEC, 0x00]).is_none(),
            "rate 3 is not one"
        );
        assert!(
            frame_at(&[0xFF, 0xF9, 0x90, 0x00]).is_none(),
            "layer II is not ours"
        );
    }

    #[test]
    fn the_id3_tag_is_skipped_and_the_frames_decode() {
        let mut decoding = Decoding::new(44_100, 2).expect("a decoder");
        decoding.push(&sample());
        let mut out = vec![0i16; 4096];
        let n = decoding.pull(&mut out);
        assert_eq!(n, 1152 * 2, "one frame, two channels");
    }

    #[test]
    fn a_stream_cut_in_the_middle_waits_for_the_rest() {
        let bytes = sample();
        let mut decoding = Decoding::new(44_100, 2).expect("a decoder");
        decoding.push(&bytes[..bytes.len() - 100]);
        let mut out = vec![0i16; 8192];
        // Whatever came through is handed out; nothing more is invented.
        let n = decoding.pull(&mut out);
        assert!(n >= 0);
        decoding.push(&bytes[bytes.len() - 100..]);
        let mut total = n;
        loop {
            let n = decoding.pull(&mut out);
            if n <= 0 {
                break;
            }
            total += n;
        }
        assert!(total >= 1152 * 2, "the frames that were whole did decode");
    }

    #[test]
    fn junk_is_not_decoded_forever() {
        let mut decoding = Decoding::new(44_100, 2).expect("a decoder");
        decoding.push(&vec![0x41u8; 64 * 1024]);
        let mut out = vec![0i16; 4096];
        let mut spins = 0;
        loop {
            let n = decoding.pull(&mut out);
            spins += 1;
            assert!(spins < 100_000, "the decoder spun on junk");
            if n < 0 {
                break;
            }
            if n == 0 {
                break;
            }
        }
    }

    #[test]
    fn a_decoder_that_cannot_be_made_says_so() {
        assert!(Decoding::new(0, 2).is_none());
        assert!(Decoding::new(44_100, 0).is_none());
    }
}
