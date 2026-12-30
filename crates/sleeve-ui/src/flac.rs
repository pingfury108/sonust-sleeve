//! Playing a stream whose server has no MP3 mirror for it.
//!
//! # Why this exists
//!
//! Every stream Sleeve asks a Sonust server for carries `format=mp3` (see
//! `sleeve_sonust::Target::stream_url`), and the real server the app was
//! measured against transcodes on demand for every track it was asked about.
//! A server that has no mirror for a track may answer with the original file
//! instead — lossless FLAC — and the app has to play that too, without the
//! phone's own audio codecs, which on this app's reference phone cannot be
//! created at all (see `mp3.rs`: creating any in-process software audio
//! `MediaCodec` there takes the process down with a native `SIGSEGV`).
//!
//! So FLAC is decoded here as well, in pure Rust (symphonia), and handed to
//! the Android host as the same raw PCM/WAV stream the MP3 path emits.
//!
//! # The shape of the call
//!
//! Java pushes nothing: a FLAC stream has to be read in the order the decoder
//! asks for it (a metadata block, then frames), and the decoder cannot say
//! half-way what it will need next. So the host passes an object with one
//! method — `int pcmFeed(byte[] buf, int off, int len)`, which reads the next
//! bytes out of the cache and the network — and the decoder pulls from it:
//!
//! ```text
//! h = nativeOpen(feed, length)   h = -1 when the bytes are not FLAC
//! nativeRate(h) / nativeChannels(h) / nativeTotalFrames(h)
//! nativePull(h, shorts, max)     samples written; 0 = needs more bytes; -1 = no more audio
//! nativeClose(h)
//! ```
//!
//! The callback runs on the thread that called `nativeOpen` / `nativePull`,
//! which is ExoPlayer's loader thread — the same thread that reads the cache
//! — so nothing crosses threads here. `pcmFeed` never returns a credential or
//! a URL: it is a byte filter like the MP3 one.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JShortArray, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia_bundle_flac::{FlacDecoder, FlacReader};

/// The Java method the decoder reads its bytes through.
const FEED: &str = "pcmFeed";
const FEED_SIG: &str = "([BII)I";

/// One FLAC stream being read: the container reader, the frame decoder, and
/// the samples decoded and not yet handed out.
struct Decoding {
    reader: FlacReader<'static>,
    decoder: FlacDecoder,
    pcm: Vec<i16>,
    /// How much of `pcm` has been handed out.
    taken: usize,
    rate: u32,
    channels: u16,
    /// Frames in the whole track (one per sample per channel), when the
    /// stream's own header says.
    total_frames: u64,
    ended: bool,
    /// Packets that would not decode, so a damaged stream ends instead of
    /// spinning.
    bad: u32,
}

/// The most consecutive packets a stream may fail to decode before it ends.
const BAD_PACKETS_MAX: u32 = 32;

impl Decoding {
    /// Wraps a stream, or `None` when those bytes are not a FLAC stream.
    ///
    /// Reads the stream's metadata at once (the reader is given the first
    /// bytes here), which is why this is the one place that can say what
    /// rate, how many channels and how long the track is.
    fn new(source: Box<dyn MediaSource + 'static>) -> Option<Self> {
        let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let reader = FlacReader::try_new(mss, FormatOptions::default()).ok()?;
        let track = reader.tracks().first()?;
        let params = match track.codec_params.as_ref()? {
            CodecParameters::Audio(params) => params.clone(),
            _ => return None,
        };
        let rate = params.sample_rate?;
        let channels = u16::try_from(params.channels.as_ref()?.count()).ok()?;
        if rate == 0 || channels == 0 {
            return None;
        }
        let decoder = FlacDecoder::try_new(&params, &AudioDecoderOptions::default()).ok()?;
        let total_frames = track.num_frames.unwrap_or(0);
        Some(Decoding {
            reader,
            decoder,
            pcm: Vec::new(),
            taken: 0,
            rate,
            channels,
            total_frames,
            ended: false,
            bad: 0,
        })
    }

    /// Decodes one packet into `pcm`, if there is one.
    ///
    /// Returns `true` when there is audio to hand out.
    fn decode_one(&mut self) -> bool {
        if self.ended {
            return false;
        }
        match self.reader.next_packet() {
            Ok(Some(packet)) => match self.decoder.decode(&packet) {
                Ok(buffer) => {
                    self.bad = 0;
                    self.pcm.clear();
                    self.taken = 0;
                    buffer.copy_to_vec_interleaved::<i16>(&mut self.pcm);
                    !self.pcm.is_empty()
                }
                Err(_) => {
                    self.bad += 1;
                    if self.bad >= BAD_PACKETS_MAX {
                        self.ended = true;
                    }
                    false
                }
            },
            // The stream ended, or it broke: either way there is no more audio.
            Ok(None) => {
                self.ended = true;
                false
            }
            Err(_) => {
                self.ended = true;
                false
            }
        }
    }

    /// Fills `out` with `max` samples, or as many as are ready.
    ///
    /// `0` means the decoder needs more bytes; `-1` that the stream has ended.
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
            if !self.decode_one() {
                if self.ended {
                    return -1;
                }
                // A packet that decoded to nothing (or would not decode):
                // look at the next one rather than hand back half a frame.
                if self.pcm.is_empty() && self.bad == 0 {
                    return 0;
                }
                continue;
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

/// A FLAC stream that reads its bytes out of the host's own stream — the
/// cache and the network, in the order the decoder asks for them.
struct JavaFeed {
    vm: JavaVM,
    stream: GlobalRef,
    /// The whole stream's length, when the host knows it.
    length: u64,
    /// How many bytes have been handed over.
    pos: u64,
    eof: bool,
}

impl JavaFeed {
    /// Asks Java for the next bytes. `0` at the end of the stream.
    fn feed(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() || self.eof {
            return Ok(0);
        }
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let want = jint::try_from(into.len()).unwrap_or(jint::MAX);
        let array = env
            .new_byte_array(want)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let got = env
            .call_method(
                &self.stream,
                FEED,
                FEED_SIG,
                &[JValue::Object(&array), JValue::Int(0), JValue::Int(want)],
            )
            .and_then(|value| value.i())
            .map_err(|e| io::Error::other(e.to_string()))?;
        if got <= 0 {
            self.eof = true;
            let _ = env.delete_local_ref(array);
            return Ok(0);
        }
        let n = (got as usize).min(into.len());
        let mut bytes = vec![0i8; n];
        let copied = env.get_byte_array_region(&array, 0, &mut bytes);
        let _ = env.delete_local_ref(array);
        copied.map_err(|e| io::Error::other(e.to_string()))?;
        // JNI hands bytes over as signed; a FLAC frame is not signed.
        for (dst, src) in into.iter_mut().zip(bytes.iter()) {
            *dst = *src as u8;
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Read for JavaFeed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.feed(buf)
    }
}

impl Seek for JavaFeed {
    fn seek(&mut self, _to: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a cached stream is read once, from its start",
        ))
    }
}

impl MediaSource for JavaFeed {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        if self.length > 0 {
            Some(self.length)
        } else {
            None
        }
    }
}

// ── The JNI surface the Android host calls ──────────────────────────────────

/// Wraps the host's stream in a FLAC reader.
///
/// Returns the handle, or `-1` when the bytes are not a FLAC stream this
/// decoder can read (`fLaC` missing, no stream info, no decoder).
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativeOpen(
    env: JNIEnv,
    _class: JClass,
    feed: JObject,
    length: jlong,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(vm) = env.get_java_vm() else {
            return -1;
        };
        let Ok(stream) = env.new_global_ref(&feed) else {
            return -1;
        };
        let source = Box::new(JavaFeed {
            vm,
            stream,
            length: length.max(0) as u64,
            pos: 0,
            eof: false,
        });
        let Some(decoding) = Decoding::new(source) else {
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

/// The stream's sample rate, in Hz.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativeRate(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(open) = open_decoders().lock() else {
            return 0;
        };
        open.get(&handle).map(|d| d.rate as jint).unwrap_or(0)
    }))
    .unwrap_or(0)
}

/// The stream's channel count.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativeChannels(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(open) = open_decoders().lock() else {
            return 0;
        };
        open.get(&handle).map(|d| d.channels as jint).unwrap_or(0)
    }))
    .unwrap_or(0)
}

/// Frames in the whole stream (one per sample per channel); `0` when its own
/// header does not say.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativeTotalFrames(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(open) = open_decoders().lock() else {
            return 0;
        };
        open.get(&handle)
            .map(|d| d.total_frames as jlong)
            .unwrap_or(0)
    }))
    .unwrap_or(0)
}

/// Pulls decoded samples out: interleaved 16-bit, at most `max` of them.
///
/// Returns how many were written, `0` when more bytes are needed, `-1` when
/// there is no more audio.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativePull(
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

/// Lets a decoder — and the Java stream it was reading through — go.
#[unsafe(no_mangle)]
pub extern "system" fn Java_top_pingfury_sleeve_Flac_nativeClose(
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

    /// A FLAC stream of a tone, made by the fixture server's own encoder: no
    /// binary asset is kept in the repository, and the audio is known.
    fn sample(secs: u32) -> Vec<u8> {
        sleeve_fixture::media::flac(secs)
    }

    fn open(bytes: Vec<u8>) -> Decoding {
        let source = Box::new(io::Cursor::new(bytes));
        Decoding::new(source).expect("a FLAC stream the decoder can read")
    }

    #[test]
    fn a_flac_stream_says_what_it_is() {
        let decoding = open(sample(1));
        assert_eq!(decoding.rate, sleeve_fixture::media::RATE);
        assert_eq!(decoding.channels, 1);
        assert_eq!(
            decoding.total_frames,
            u64::from(sleeve_fixture::media::RATE)
        );
    }

    #[test]
    fn a_flac_stream_decodes_to_the_samples_it_was_made_of() {
        let mut decoding = open(sample(1));
        let mut out = vec![0i16; 8192];
        let mut total = 0usize;
        let mut loudest = 0i16;
        loop {
            let n = decoding.pull(&mut out);
            if n < 0 {
                break;
            }
            assert_ne!(n, 0, "the stream ended without saying so");
            for s in &out[..n as usize] {
                loudest = loudest.max(s.abs());
            }
            total += n as usize;
        }
        assert_eq!(
            total,
            sleeve_fixture::media::RATE as usize,
            "one second of frames, one channel"
        );
        assert!(loudest > 1000, "the tone is not silence: {loudest}");
    }

    #[test]
    fn what_is_not_flac_is_not_a_stream() {
        // The fixture's WAV, and a pile of junk.
        assert!(Decoding::new(Box::new(io::Cursor::new(sleeve_fixture::media::wav(1)))).is_none());
        assert!(Decoding::new(Box::new(io::Cursor::new(vec![0x41u8; 4096]))).is_none());
    }

    #[test]
    fn a_stream_cut_in_the_middle_stops_rather_than_spinning() {
        let whole = sample(1);
        let cut = whole[..whole.len() / 2].to_vec();
        let mut decoding = open(cut);
        let mut out = vec![0i16; 8192];
        let mut spins = 0;
        loop {
            spins += 1;
            assert!(spins < 10_000, "the decoder spun on a truncated stream");
            if decoding.pull(&mut out) <= 0 {
                break;
            }
        }
    }
}
