package top.pingfury.sleeve;

/**
 * The FLAC decoder that lives in the app's own library ({@code libnsh.so},
 * {@code crates/sleeve-ui/src/flac.rs}).
 *
 * <p>Sleeve asks every server for the MP3 mirror of a track, and the real one
 * the app was measured against transcodes on demand for every track it was
 * asked about. A server with no mirror for a track may answer with the
 * original file instead — lossless FLAC — and the app has to play that as
 * well. The phone's own audio codecs cannot be used for it: creating any
 * in-process software audio {@code MediaCodec} on this project's reference
 * phone kills the process with a native {@code SIGSEGV} (see {@link Mp3}).
 *
 * <p>So FLAC is decoded here too: symphonia, in the app's process, handed to
 * ExoPlayer as the same raw PCM/WAV stream the MP3 path emits.
 *
 * <p>Unlike MP3, the decoder pulls its bytes: {@code feed} is the stream that
 * reads them (the cache and the network, in {@link PcmDataSource#pcmFeed}),
 * and the decoder asks for them in the order a FLAC stream has to be read.
 * The calls happen on the thread that reads the track — nothing crosses
 * threads here, and the callback is given no URL and no credential.
 */
final class Flac {
    private Flac() {}

    /**
     * Wraps a stream in a FLAC reader.
     *
     * @param feed the object the bytes are read through: its
     *     {@code int pcmFeed(byte[] buf, int off, int len)} reads the next
     *     bytes and answers 0 at the end of the stream
     * @param length how long the stream is, when the host knows
     * @return the handle, or {@code -1} when the bytes are not FLAC this build
     *     can read
     */
    static native long nativeOpen(Object feed, long length);

    /** The stream's sample rate, in Hz. */
    static native int nativeRate(long handle);

    /** The stream's channel count. */
    static native int nativeChannels(long handle);

    /** Frames in the whole stream, or 0 when its own header does not say. */
    static native long nativeTotalFrames(long handle);

    /**
     * Pulls decoded samples: interleaved signed 16-bit, at most {@code max}.
     *
     * @return how many samples were written, or {@code -1} when the stream has
     *     ended
     */
    static native int nativePull(long handle, short[] out, int max);

    /** Lets a decoder — and the stream it was reading through — go. */
    static native void nativeClose(long handle);
}
