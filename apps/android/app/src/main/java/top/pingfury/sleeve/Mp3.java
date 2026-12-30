package top.pingfury.sleeve;

/**
 * The MP3 decoder that lives in the app's own library ({@code libnsh.so},
 * {@code crates/sleeve-ui/src/mp3.rs}).
 *
 * <p>Sleeve plays an MP3 mirror of every track, and Android's usual way to
 * decode one is {@code MediaCodec}. On this app's reference phone (Xiaomi
 * MIX 4, MIUI 14 / Android 14) creating <em>any</em> in-process software audio
 * codec — {@code c2.android.mp3.decoder}, {@code OMX.google.mp3.decoder},
 * {@code c2.android.flac.decoder} — kills the process with a native
 * {@code SIGSEGV}; a 8 KB app whose only statement is
 * {@code MediaCodec.createByCodecName("c2.android.mp3.decoder")} dies the same
 * way, so it is the phone's codec stack and not any one app's use of it.
 * {@code MediaPlayer} still works there, because it decodes in the media
 * server's process — but a {@code MediaPlayer} cannot sit behind Media3's
 * cache, playlist and session.
 *
 * <p>So Sleeve decodes the mirror itself: bytes in, interleaved 16-bit PCM out.
 * Nothing here touches the network or the file system; {@link PcmDataSource}
 * feeds it from the cache and hands ExoPlayer the PCM as a WAV stream, which
 * needs no codec at all. A lossless stream is decoded the same way, by
 * {@link Flac}.
 *
 * <p>Every call takes the handle {@link #nativeOpen} returned. A handle is only
 * used from the thread that made it (ExoPlayer's loader), and a decoder that
 * crashes is caught in Rust — nothing here throws across the JNI boundary.
 */
final class Mp3 {
    private Mp3() {}

    /**
     * Starts a decoder for {@code rate} Hz in {@code channels} channels.
     *
     * @return the handle, or {@code -1} when no decoder could be made
     */
    static native long nativeOpen(int rate, int channels);

    /** Hands the decoder the bytes that have arrived. Takes all of them. */
    static native int nativePush(long handle, byte[] bytes, int offset, int length);

    /**
     * Pulls decoded samples: interleaved signed 16-bit, at most {@code max}.
     *
     * @return how many samples were written, {@code 0} when more bytes are
     *     needed, {@code -1} when there is no more audio
     */
    static native int nativePull(long handle, short[] out, int max);

    /** Lets a decoder go. */
    static native void nativeClose(long handle);
}
