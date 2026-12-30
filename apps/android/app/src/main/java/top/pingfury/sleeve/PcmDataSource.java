package top.pingfury.sleeve;

import android.net.Uri;
import android.util.Log;

import androidx.media3.common.C;
import androidx.media3.datasource.BaseDataSource;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DataSpec;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.HashMap;
import java.util.Map;

/**
 * The stream ExoPlayer plays: what the cache and the network hold, decoded in
 * this process to the raw PCM a WAV file carries.
 *
 * <p>Why not let ExoPlayer decode the audio itself? Because that means
 * {@code MediaCodec}, and on this app's reference phone creating any
 * in-process software audio codec kills the process (see {@link Mp3}). Raw PCM
 * needs no codec: it is the same path the fixture's WAV takes, and it plays
 * for hours.
 *
 * <p>So this data source sits between ExoPlayer and {@link PlaybackCache}'s
 * cached stream and does three things:
 *
 * <ul>
 *   <li>It sniffs the stream once per track (the first bytes through the same
 *       cache, so an offline replay reads them off the phone): an MP3 mirror
 *       starts with {@code ID3} or an MPEG frame, a lossless stream with
 *       {@code fLaC}, the fixture's audio with {@code RIFF}.
 *   <li>For an MP3 it hands ExoPlayer a WAV stream: a 44-byte header whose
 *       data length is the track's own duration, then PCM decoded from the
 *       MP3 as it arrives. Seeking opens the cached stream at the MP3 byte
 *       the time asked for, so a seek does not decode the minutes before it.
 *   <li>For a FLAC — the lossless original a server answers with when it has
 *       no MP3 mirror for a track — it hands the same WAV stream, decoded by
 *       {@link Flac}. The decoder reads its bytes through {@link #pcmFeed},
 *       which is this class reading the cached stream, so the two sit on the
 *       same thread. A seek here decodes from the top and drops the frames
 *       before it: a lossless stream has no fixed frame size to jump to.
 *   <li>A WAV is handed through unchanged (it is raw PCM already). Anything
 *       else is refused with an {@link IOException} rather than passed to the
 *       phone's decoders, which is what would kill the process.
 * </ul>
 *
 * <p>The audio itself is cached under the key {@code sleeve:v1:<scope>:<track>:mp3} —
 * never the URL, which carries the listener's API key. This class only reads
 * through that cache.
 */
final class PcmDataSource extends BaseDataSource {
    private static final String TAG = "Sleeve";

    /** The WAV header this data source makes: 16-bit PCM, any rate, any channels. */
    private static final int HEADER = 44;

    /** How many samples are pulled out of the decoder at a time. */
    private static final int SAMPLES_PER_PULL = 4096;

    /** How many MP3 bytes are handed to the decoder at a time. */
    private static final int MP3_CHUNK = 16 * 1024;

    /** Seeking further in than this decodes from the top and drops samples instead. */
    private static final double SEEK_FROM_TOP_SECONDS = 3.0;

    /** What a stream is, as its first bytes say. */
    private static final int OTHER = 0;
    private static final int WAVE = 1;
    private static final int MP3 = 2;
    private static final int FLAC = 3;

    /** What the first bytes of a stream say about it. One per track, one probe. */
    private static final class Format {
        int kind = OTHER;
        int rate;
        int channels;
        int firstFrame;
        long totalBytes = C.LENGTH_UNSET;
        int bitrateKbps;
    }

    /** Probed formats, by cache key: a stream's own shape, read once. */
    private static final Map<String, Format> FORMATS = new HashMap<>();

    private final DataSource.Factory upstream;
    /** Where the audio is kept, for saying whether a track is already here. */
    private final PlaybackCache audio;

    // Everything below is per open(): a seek opens again.
    private DataSource source;
    private Uri uri;
    private boolean passthrough;
    private int kind;
    private long durationMs;
    private int rate;
    private int channels;
    private long pcmTotal = C.LENGTH_UNSET;
    private long headerLeft;
    private final byte[] header = new byte[HEADER];
    private long decoder = -1;
    private final short[] samples = new short[SAMPLES_PER_PULL];
    private final byte[] pcm = new byte[SAMPLES_PER_PULL * 2];
    private int pcmAt;
    private int pcmLen;
    private long discard;
    private boolean ended;

    PcmDataSource(DataSource.Factory upstream, PlaybackCache audio) {
        super(false);
        this.upstream = upstream;
        this.audio = audio;
    }

    @Override
    public long open(DataSpec dataSpec) throws IOException {
        transferInitializing(dataSpec);
        uri = dataSpec.uri;
        durationMs = durationOf(uri);
        Uri bare = uri.getFragment() == null ? uri : uri.buildUpon().fragment(null).build();

        Format format = formatFor(dataSpec.key, bare);
        kind = format.kind;
        // What the stream is, and whether it is already on the phone. The key
        // is the app's own, the format is a name: neither is a credential.
        Log.i(TAG, "stream " + dataSpec.key + ": " + name(kind)
                + (audio != null && audio.whole(dataSpec.key, format.totalBytes)
                        ? ", whole on the phone"
                        : ", from the network"));

        if (kind == WAVE) {
            // Raw PCM already: no codec is needed, so it is handed over as it
            // is — the same stream the phone played before this class existed.
            passthrough = true;
            source = upstream.createDataSource();
            long length = source.open(withUri(dataSpec, bare));
            transferStarted(dataSpec);
            return length;
        }
        if (kind == OTHER) {
            // Neither MP3, nor FLAC, nor a WAV: the phone's own decoders are
            // not usable in this app (see Mp3), so this is refused rather
            // than handed to one that would take the process down.
            throw new IOException("unsupported stream: not MP3, FLAC or WAV");
        }

        passthrough = false;

        // Where the stream was opened: a seek asks for a byte of the WAV.
        long position = dataSpec.position;
        long pcmAtByte = Math.max(0, position - HEADER);

        if (kind == FLAC) {
            rate = 0; // read back from the stream's own header below
            channels = 0;
            source = upstream.createDataSource();
            source.open(new DataSpec.Builder()
                    .setUri(bare)
                    .setKey(dataSpec.key)
                    .build());
            decoder = Flac.nativeOpen(this, format.totalBytes);
            if (decoder < 0) {
                source.close();
                throw new IOException("the stream is not FLAC this build can read");
            }
            rate = Flac.nativeRate(decoder);
            channels = Flac.nativeChannels(decoder);
            if (rate <= 0 || channels <= 0) {
                source.close();
                throw new IOException("the FLAC stream says no rate or no channels");
            }
            long frames = Flac.nativeTotalFrames(decoder);
            pcmTotal = frames > 0
                    ? frames * channels * 2
                    : pcmBytes(format, durationMs);
            // No frame size to jump to in a lossless stream: decode from the
            // top and drop the frames before the place asked for.
            discard = pcmAtByte / (2L * channels);
            makeHeader();
            headerLeft = Math.max(0, HEADER - position);
            pcmAt = 0;
            pcmLen = 0;
            ended = false;
            transferStarted(dataSpec);
            return pcmTotal == C.LENGTH_UNSET ? C.LENGTH_UNSET : HEADER + pcmTotal;
        }

        // The MP3 mirror.
        rate = format.rate;
        channels = format.channels;
        pcmTotal = pcmBytes(format, durationMs);
        long targetSample = channels > 0 ? pcmAtByte / (2L * channels) : 0;
        long mp3At = format.firstFrame;
        discard = 0;
        if (targetSample > 0) {
            double seconds = targetSample / (double) rate;
            if (seconds > SEEK_FROM_TOP_SECONDS) {
                long perSecond = format.totalBytes > 0 && durationMs > 0
                        ? (long) (format.totalBytes * 1000.0 / durationMs)
                        : format.bitrateKbps * 1000L / 8;
                mp3At = Math.min(
                        format.firstFrame + (long) (seconds * perSecond),
                        format.totalBytes > 0 ? format.totalBytes - 1 : Long.MAX_VALUE);
            } else {
                // Only a little way in: decode from the top and drop what is
                // before the place asked for, exactly.
                mp3At = format.firstFrame;
                discard = targetSample;
            }
        }

        source = upstream.createDataSource();
        source.open(new DataSpec.Builder()
                .setUri(bare)
                .setKey(dataSpec.key)
                .setPosition(mp3At)
                .build());
        decoder = Mp3.nativeOpen(rate, channels);
        if (decoder < 0) {
            source.close();
            throw new IOException("no MP3 decoder in this build");
        }
        makeHeader();
        headerLeft = Math.max(0, HEADER - position);
        pcmAt = 0;
        pcmLen = 0;
        ended = false;
        transferStarted(dataSpec);
        return pcmTotal == C.LENGTH_UNSET ? C.LENGTH_UNSET : HEADER + pcmTotal;
    }

    @Override
    public int read(byte[] buffer, int offset, int length) throws IOException {
        if (length == 0) {
            return 0;
        }
        if (passthrough) {
            int read = source.read(buffer, offset, length);
            if (read > 0) {
                bytesTransferred(read);
            }
            return read;
        }

        int written = 0;
        if (headerLeft > 0) {
            int from = (int) (HEADER - headerLeft);
            int n = (int) Math.min(headerLeft, length);
            System.arraycopy(header, from, buffer, offset, n);
            headerLeft -= n;
            offset += n;
            length -= n;
            written += n;
        }
        while (length > 0) {
            if (pcmAt < pcmLen) {
                int n = Math.min(length, pcmLen - pcmAt);
                System.arraycopy(pcm, pcmAt, buffer, offset, n);
                pcmAt += n;
                offset += n;
                length -= n;
                written += n;
                continue;
            }
            if (ended || !decode()) {
                ended = true;
                break;
            }
        }
        if (written == 0) {
            return C.RESULT_END_OF_INPUT;
        }
        bytesTransferred(written);
        return written;
    }

    /**
     * Decodes until there are PCM bytes to hand out.
     *
     * @return false when the stream has no more audio
     */
    private boolean decode() throws IOException {
        while (true) {
            int got = kind == FLAC
                    ? Flac.nativePull(decoder, samples, samples.length)
                    : Mp3.nativePull(decoder, samples, samples.length);
            if (got < 0) {
                return false;
            }
            if (got > 0) {
                int from = 0;
                if (discard > 0) {
                    long drop = Math.min(discard * channels, got);
                    from = (int) drop;
                    discard -= from / channels;
                    if (from >= got) {
                        continue;
                    }
                }
                int n = got - from;
                ByteBuffer.wrap(pcm).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                        .put(samples, from, n);
                pcmAt = 0;
                pcmLen = n * 2;
                return true;
            }
            if (kind == FLAC) {
                // The FLAC decoder reads its bytes through pcmFeed, on this
                // very thread: nothing more to hand it, and nothing came out.
                return false;
            }
            byte[] chunk = new byte[MP3_CHUNK];
            int read = source.read(chunk, 0, chunk.length);
            if (read == C.RESULT_END_OF_INPUT || read <= 0) {
                return false;
            }
            Mp3.nativePush(decoder, chunk, 0, read);
        }
    }

    /**
     * Hands the FLAC decoder the bytes that arrive from the cache and the
     * network, as it asks for them (see {@link Flac}).
     *
     * <p>Called by the decoder on the thread that is reading this data source,
     * so it is simply the same read. {@code 0} is the end of the stream; a
     * failure is the end too, and the track ends rather than the process.
     *
     * @return how many bytes were put in `buffer`, or 0 at the end
     */
    int pcmFeed(byte[] buffer, int offset, int length) {
        if (source == null || length <= 0) {
            return 0;
        }
        try {
            int read = source.read(buffer, offset, length);
            if (read == C.RESULT_END_OF_INPUT || read <= 0) {
                return 0;
            }
            return read;
        } catch (IOException e) {
            Log.w(TAG, "feed: " + e.getClass().getSimpleName());
            return 0;
        }
    }

    @Override
    public Uri getUri() {
        return uri;
    }

    @Override
    public void close() throws IOException {
        try {
            if (decoder >= 0) {
                if (kind == FLAC) {
                    Flac.nativeClose(decoder);
                } else {
                    Mp3.nativeClose(decoder);
                }
                decoder = -1;
            }
            if (source != null) {
                source.close();
                source = null;
            }
        } finally {
            if (!passthrough) {
                transferEnded();
            }
        }
    }

    /** A stream's kind, for the line this data source logs. */
    private static String name(int kind) {
        return switch (kind) {
            case MP3 -> "mp3";
            case FLAC -> "flac";
            case WAVE -> "wav";
            default -> "unknown";
        };
    }

    /** The track's duration, as the plan that queued it said: {@code #dm=<ms>}. */
    private static long durationOf(Uri uri) {
        String fragment = uri.getFragment();
        if (fragment == null || !fragment.startsWith("dm=")) {
            return 0;
        }
        try {
            return Long.parseLong(fragment.substring(3));
        } catch (NumberFormatException e) {
            return 0;
        }
    }

    private static DataSpec withUri(DataSpec dataSpec, Uri uri) {
        return dataSpec.buildUpon().setUri(uri).build();
    }

    /** The PCM the track's duration comes to, in bytes. */
    private static long pcmBytes(Format format, long durationMs) {
        long ms = durationMs;
        if (ms <= 0 && format.totalBytes > 0 && format.bitrateKbps > 0) {
            // No duration in the queue entry: the mirror is a constant bitrate,
            // so its own length says how long it is.
            long audio = Math.max(0, format.totalBytes - format.firstFrame);
            ms = audio * 8 / format.bitrateKbps;
        }
        if (ms <= 0) {
            return C.LENGTH_UNSET;
        }
        return ms * format.rate * format.channels * 2 / 1000;
    }

    /** The 44 bytes of a WAV header around a PCM stream of {@link #pcmTotal}. */
    private void makeHeader() {
        long data = pcmTotal == C.LENGTH_UNSET ? 0xFFFFFFFFL : pcmTotal;
        int byteRate = rate * channels * 2;
        ByteBuffer h = ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN);
        h.put((byte) 'R').put((byte) 'I').put((byte) 'F').put((byte) 'F');
        h.putInt((int) (36 + data));
        h.put((byte) 'W').put((byte) 'A').put((byte) 'V').put((byte) 'E');
        h.put((byte) 'f').put((byte) 'm').put((byte) 't').put((byte) ' ');
        h.putInt(16);
        h.putShort((short) 1);                 // PCM
        h.putShort((short) channels);
        h.putInt(rate);
        h.putInt(byteRate);
        h.putShort((short) (channels * 2));    // block align
        h.putShort((short) 16);                // bits per sample
        h.put((byte) 'd').put((byte) 'a').put((byte) 't').put((byte) 'a');
        h.putInt((int) data);
    }

    /**
     * What the first bytes of a track say: is it an MP3 mirror, a lossless
     * FLAC original or a WAV — and, for an MP3, at what rate, in how many
     * channels, and where does its first frame start?
     *
     * <p>Read through the cache, so a track that was played once is sniffed
     * again off the phone without a network.
     */
    private Format formatFor(String key, Uri bare) throws IOException {
        if (key != null) {
            synchronized (FORMATS) {
                Format known = FORMATS.get(key);
                if (known != null) {
                    return known;
                }
            }
        }
        Format format = probe(key, bare);
        if (key != null) {
            synchronized (FORMATS) {
                if (FORMATS.size() > 256) {
                    FORMATS.clear();
                }
                FORMATS.put(key, format);
            }
        }
        return format;
    }

    private Format probe(String key, Uri bare) throws IOException {
        Format format = new Format();
        DataSource probe = upstream.createDataSource();
        try {
            DataSpec spec = new DataSpec.Builder().setUri(bare).setKey(key).build();
            long length = probe.open(spec);
            format.totalBytes = length;
            byte[] head = new byte[10];
            int read = readFully(probe, head, head.length);
            if (read < 4) {
                return format;
            }
            if (head[0] == 'f' && head[1] == 'L' && head[2] == 'a' && head[3] == 'C') {
                format.kind = FLAC;
                return format;
            }
            if (head[0] == 'R' && head[1] == 'I' && head[2] == 'F' && head[3] == 'F') {
                format.kind = WAVE;
                return format;
            }
            long at = 0;
            if (head[0] == 'I' && head[1] == 'D' && head[2] == '3' && read >= 10) {
                // An ID3v2 tag: its size is four seven-bit bytes at offset 6.
                long size = ((head[6] & 0x7F) << 21) | ((head[7] & 0x7F) << 14)
                        | ((head[8] & 0x7F) << 7) | (head[9] & 0x7F);
                long footer = (head[5] & 0x10) != 0 ? 10 : 0;
                at = 10 + size + footer;
                probe.close();
                probe = upstream.createDataSource();
                probe.open(new DataSpec.Builder()
                        .setUri(bare).setKey(key).setPosition(at).build());
            }
            byte[] window = new byte[4096];
            int n = readFully(probe, window, window.length);
            for (int i = 0; i + 4 <= n; i++) {
                int parsed = frameAt(window, i);
                if (parsed > 0) {
                    format.kind = MP3;
                    format.firstFrame = (int) (at + i);
                    format.rate = probedRate;
                    format.channels = probedChannels;
                    format.bitrateKbps = probedBitrateKbps;
                    return format;
                }
            }
            return format;
        } catch (IOException e) {
            // A head that cannot be read is not a reason to guess: the caller
            // sees the same failure it would have seen from the stream itself.
            throw e;
        } finally {
            try {
                probe.close();
            } catch (IOException ignored) {
                // Already closed: nothing to undo.
            }
        }
    }

    /** What the frame header found by {@link #frameAt} says, for the probe. */
    private int probedRate;
    private int probedChannels;
    private int probedBitrateKbps;

    /**
     * Reads a whole buffer, or as much as the stream has.
     */
    private static int readFully(DataSource source, byte[] into, int length) throws IOException {
        int at = 0;
        while (at < length) {
            int n = source.read(into, at, length - at);
            if (n == C.RESULT_END_OF_INPUT) {
                break;
            }
            if (n <= 0) {
                break;
            }
            at += n;
        }
        return at;
    }

    /**
     * Reads an MPEG Layer III frame header at {@code at}, if one is there, and
     * leaves the rate, channels and bitrate in this data source's fields.
     *
     * @return the frame's length in bytes, or -1 when there is no frame
     */
    private int frameAt(byte[] buf, int at) {
        if (buf.length - at < 4) {
            return -1;
        }
        int b0 = buf[at] & 0xFF;
        int b1 = buf[at + 1] & 0xFF;
        int b2 = buf[at + 2] & 0xFF;
        int b3 = buf[at + 3] & 0xFF;
        if (b0 != 0xFF || (b1 & 0xE0) != 0xE0) {
            return -1;
        }
        int version = (b1 >> 3) & 0x03;   // 3 = MPEG-1, 2 = MPEG-2, 0 = MPEG-2.5
        int layer = (b1 >> 1) & 0x03;     // 1 = Layer III
        if (layer != 1 || version == 1) {
            return -1;
        }
        int[] mpeg1 = {0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0};
        int[] mpeg2 = {0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0};
        int kbps = (version == 3 ? mpeg1 : mpeg2)[(b2 >> 4) & 0x0F];
        if (kbps == 0) {
            return -1;
        }
        int[] rates = switch (version) {
            case 3 -> new int[] {44100, 48000, 32000, 0};
            case 2 -> new int[] {22050, 24000, 16000, 0};
            default -> new int[] {11025, 12000, 8000, 0};
        };
        int hz = rates[(b2 >> 2) & 0x03];
        if (hz == 0) {
            return -1;
        }
        int padding = (b2 >> 1) & 0x01;
        int len = ((version == 3 ? 144000 : 72000) * kbps / hz) + padding;
        if (len < 4) {
            return -1;
        }
        probedRate = hz;
        probedChannels = ((b3 >> 6) & 0x03) == 3 ? 1 : 2;
        probedBitrateKbps = kbps;
        return len;
    }
}
