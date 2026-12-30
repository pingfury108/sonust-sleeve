package top.pingfury.sleeve;

import android.content.Context;
import android.net.Uri;
import android.util.Log;

import androidx.media3.common.C;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.DataSpec;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.datasource.cache.Cache;
import androidx.media3.datasource.cache.CacheDataSource;
import androidx.media3.datasource.cache.CacheKeyFactory;
import androidx.media3.datasource.cache.CacheWriter;
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor;
import androidx.media3.datasource.cache.SimpleCache;
import androidx.media3.database.StandaloneDatabaseProvider;

import java.io.File;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;

/**
 * The audio Sleeve keeps on the phone.
 *
 * <p>A phone on a weak network should not have to fetch a track twice. Every
 * stream the player opens goes through a {@link SimpleCache} on the app's own
 * storage, so what has been played once is played again from disk — and, on a
 * network that has gone away, is played at all. The cache is capped at
 * {@link #MAX_BYTES} with a least-recently-used evictor, so a library of
 * lossless files cannot fill the phone: entries are whole tracks or the parts
 * of them that were read, and the oldest go first.
 *
 * <p><b>The key is not the URL.</b> A Sonust stream URL carries the listener's
 * API key in its query string, and the cache keeps its keys in a file name and
 * an index on disk — so a key taken from the URL would be the credential
 * written out in the clear a second time. The app hands every track a key of
 * its own ({@code ck} in the player's plan: cache revision, a hash of which
 * library the track came from, the track's id and the format). Media3 copies
 * it into the request, {@link #KEYS} returns it unchanged, and the URL never
 * becomes part of a file name or a log line. A request that arrives without a
 * key was not planned by the app; it gets a key made of a hash of its path
 * with the query stripped, so it still cannot write a credential down.
 *
 * <p>One instance per process: {@link SimpleCache} locks its directory, and two
 * of them over the same folder would fight. {@link SleevePlayer} and
 * {@link CacheBridge} both come through {@link #get}.
 */
final class PlaybackCache {
    private static final String TAG = "Sleeve";

    /** How much audio the cache may hold before the least recently used goes. */
    static final long MAX_BYTES = 512L * 1024 * 1024;

    /**
     * How much of the next track is fetched ahead of time. A megabyte of a
     * ~320 kbps MP3 mirror is about 25 seconds of audio: enough that pressing
     * "next" starts at once, small enough that fetching it beside the track
     * playing now does not take the bandwidth that one needs.
     */
    static final long PREFETCH_BYTES = 1024L * 1024;

    /** How long a prefetch waits for the playing track to be comfortably ahead. */
    private static final long PREFETCH_PATIENCE_MS = 60_000;

    /** How often it looks whether the playing track has got ahead enough. */
    private static final long PREFETCH_POLL_MS = 1_000;

    /** The folder under the app's cache directory. */
    private static final String DIR = "audio";

    /**
     * The key factory: the app's key when there is one, a hash of the path
     * when there is not — never the URL, whose query holds the credential.
     */
    private static final CacheKeyFactory KEYS = spec -> {
        String key = spec.key;
        if (key != null && !key.isEmpty()) {
            return key;
        }
        return "sleeve:v1:unkeyed:" + Integer.toHexString(bareUri(spec.uri).hashCode());
    };

    private static PlaybackCache instance;

    private final SimpleCache cache;
    private final CacheDataSource.Factory factory;
    private final ExecutorService prefetcher = Executors.newSingleThreadExecutor(runnable -> {
        Thread thread = new Thread(runnable, "sleeve-prefetch");
        thread.setDaemon(true);
        return thread;
    });
    /** The prefetch running now, so the next one can stop it. */
    private final AtomicReference<CacheWriter> writing = new AtomicReference<>();
    /** Which prefetch is the current one; an older job sees it is not and stops. */
    private final AtomicLong generation = new AtomicLong();

    private PlaybackCache(Context context) {
        File dir = new File(context.getCacheDir(), DIR);
        StandaloneDatabaseProvider database = new StandaloneDatabaseProvider(context);
        this.cache = new SimpleCache(dir, new LeastRecentlyUsedCacheEvictor(MAX_BYTES), database);
        DataSource.Factory upstream = new DefaultHttpDataSource.Factory()
                .setConnectTimeoutMs(15_000)
                .setReadTimeoutMs(20_000)
                .setAllowCrossProtocolRedirects(true);
        this.factory = new CacheDataSource.Factory()
                .setCache(cache)
                .setCacheKeyFactory(KEYS)
                .setUpstreamDataSourceFactory(upstream)
                // A cache that cannot be read or written is not a reason to
                // stop the music: fall back to the network and carry on.
                .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR);
    }

    /** The process's cache, made on first use. */
    static synchronized PlaybackCache get(Context context) {
        if (instance == null) {
            instance = new PlaybackCache(context.getApplicationContext());
        }
        return instance;
    }

    /**
     * The cache in front of the network, for the prefetcher and for a stream
     * handed straight through: what is on disk comes from disk, the rest from
     * the server and lands on disk as it plays.
     */
    CacheDataSource.Factory dataSourceFactory() {
        return factory;
    }

    /**
     * What the player reads a track's audio through: what the cache holds,
     * decoded in this process to the PCM a WAV carries.
     *
     * <p>The decoders are here because the phone's own audio codecs are not
     * usable in an app — see {@link Mp3} and {@link Flac}. The cache still
     * holds what the server sent, under the key {@code sleeve:v1:<scope>:<track>:mp3}:
     * an MP3 mirror, or the lossless original when a server has no mirror for
     * a track. The fixture's WAV is handed through untouched, and a stream
     * that is none of the three is refused rather than given to a codec.
     */
    DataSource.Factory streamFactory() {
        return () -> new PcmDataSource(factory, this);
    }

    /** The cache itself, for the player and for the prefetcher. */
    Cache cache() {
        return cache;
    }

    /**
     * Whether the whole of a track is on the phone already.
     *
     * <p>The length is what the stream answered with: if that many bytes are
     * cached, playing the track now reads nothing from the network — which is
     * what an offline replay is, and what the player says it is doing. The key
     * is the app's own ({@code sleeve:v1:<scope>:<track>:mp3}), never a URL.
     */
    boolean whole(String key, long length) {
        if (key == null || key.isEmpty() || length <= 0) {
            return false;
        }
        try {
            return cache.getCachedBytes(key, 0, length) >= length;
        } catch (Exception e) {
            Log.w(TAG, "whole: " + e.getClass().getSimpleName());
            return false;
        }
    }

    /** How many bytes of audio are on disk. */
    long bytes() {
        return cache.getCacheSpace();
    }

    /** How many entries (tracks, or parts of tracks) they are in. */
    int entries() {
        return cache.getKeys().size();
    }

    /**
     * Empties the cache. The entries go; what is playing now keeps playing —
     * the player is holding what it buffered, and it reads what it loses next
     * from the network.
     */
    void clear() {
        stopPrefetch();
        for (String key : cache.getKeys()) {
            cache.removeResource(key);
        }
    }

    /**
     * Where a track's audio is fetched from, without the credentials: the
     * parts of the URL that say which endpoint it is, and none of the query.
     */
    private static String bareUri(Uri uri) {
        if (uri == null) {
            return "";
        }
        String path = uri.getPath() == null ? "" : uri.getPath();
        return uri.getScheme() + "://" + uri.getHost() + path;
    }

    /**
     * Fetches the beginning of a track into the cache, in the background,
     * while another one plays.
     *
     * <p>{@code ready} is asked first: the prefetch starts only once the track
     * playing now is far enough ahead that the network can spare the
     * bandwidth, and gives up after {@link #PREFETCH_PATIENCE_MS}. Nothing
     * here is allowed to touch playback: every failure is swallowed, because a
     * track that could not be fetched ahead is simply a track that will be
     * fetched when it is asked for.
     *
     * @param key the cache key the app gave the track (never the URL)
     * @param url the stream URL, used for the request only
     * @param ready whether the player can spare the bandwidth now — asked on
     *     the prefetch thread, so it must read a flag and not the player
     *     (ExoPlayer is bound to the thread that made it)
     */
    void prefetch(String key, String url, Ready ready) {
        if (key == null || key.isEmpty() || url == null || url.isEmpty()) {
            return;
        }
        // Already here: the beginning of this track is on disk.
        if (cache.getCachedBytes(key, 0, PREFETCH_BYTES) >= PREFETCH_BYTES) {
            return;
        }
        final long mine = generation.incrementAndGet();
        stopWriting();
        try {
            prefetcher.execute(() -> {
                try {
                    long waited = 0;
                    while (!ready.canSpare() && waited < PREFETCH_PATIENCE_MS) {
                        if (generation.get() != mine) {
                            return;
                        }
                        Thread.sleep(PREFETCH_POLL_MS);
                        waited += PREFETCH_POLL_MS;
                    }
                    if (generation.get() != mine) {
                        return;
                    }
                    DataSpec spec = new DataSpec.Builder()
                            .setUri(url)
                            .setKey(key)
                            .setPosition(0)
                            .setLength(PREFETCH_BYTES)
                            .build();
                    CacheWriter writer = new CacheWriter(
                            factory.createDataSource(), spec, new byte[64 * 1024], null);
                    writing.set(writer);
                    writer.cache();
                } catch (Exception e) {
                    // A prefetch is an optimisation: a track that could not be
                    // fetched ahead is fetched when it is asked for.
                    Log.w(TAG, "prefetch: " + e.getClass().getSimpleName());
                } finally {
                    writing.set(null);
                }
            });
        } catch (Exception e) {
            Log.w(TAG, "prefetch: " + e.getClass().getSimpleName());
        }
    }

    /** Stops the prefetch running now, if any: the track it was for is not next any more. */
    void stopPrefetch() {
        generation.incrementAndGet();
        stopWriting();
    }

    /** Cancels the write in flight, so its thread is free for the next one. */
    private void stopWriting() {
        CacheWriter writer = writing.getAndSet(null);
        if (writer != null) {
            try {
                writer.cancel();
            } catch (Exception ignored) {
                // Nothing to do: it was already finishing.
            }
        }
    }

    /** Whether the player can spare the bandwidth for a prefetch right now. */
    interface Ready {
        /**
         * True when the track playing now is buffered far enough ahead. Called
         * on the prefetch thread: it reads a flag, it does not ask the player.
         */
        boolean canSpare();
    }
}
