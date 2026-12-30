package top.pingfury.sleeve;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.datasource.DataSourceBitmapLoader;
import androidx.media3.exoplayer.DefaultLoadControl;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.mediacodec.MediaCodecInfo;
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.session.CacheBitmapLoader;
import androidx.media3.session.MediaSession;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Sleeve's player on Android: one {@link ExoPlayer} and the {@link MediaSession}
 * the system talks to.
 *
 * <p>The app in {@code crates/sleeve-ui} decides <em>what</em> plays: the queue
 * and its rules are the {@code sleeve-core} reducer's, and it hands this class
 * one plan — the play order, where the cursor is, the repeat mode, whether it
 * plays. This class decides nothing about the queue: it plays the plan, and it
 * plays it on its own when the screen is gone, because a media key, the lock
 * screen or the end of a track has to work while no app is there to ask. What
 * only the decoder knows — how far in, how long, whether it sounds, and which
 * track it is on now — goes back to the app.
 */
final class SleevePlayer implements Player.Listener {
    private static final String TAG = "Sleeve";

    /** The revision of the app host channel this class speaks. */
    static final int PROTOCOL = 1;

    private static SleevePlayer instance;

    private final Context context;
    private final ExoPlayer player;
    private final MediaSession session;
    private final Handler main = new Handler(Looper.getMainLooper());

    /** The plan as the app last sent it, for a screen that is rebuilt. */
    private long rev = 1;
    private JSONArray items = new JSONArray();
    private String repeat = "off";
    private boolean shuffle;
    private boolean playing;
    /** Where the plan itself put playback, before the player refined it. */
    private int cursor;

    private boolean polling;
    private boolean ticking;
    /** When the snapshot was last written (elapsedRealtime). */
    private long lastPersist;

    /**
     * What a persisted snapshot keeps of a track: everything the app needs to
     * draw it and to rebuild its queue — and nothing that carries the
     * credentials. The stream and cover URLs are not here; the app makes them
     * again from the connection when it comes back.
     */
    private static final String[] KEPT_FIELDS = {
        "id", "title", "artist", "album", "albumId", "cover", "durationMs", "playable",
    };

    /**
     * The vault key the playback snapshot is kept under: the queue and where it
     * was, so a process the system killed comes back where it stopped. It goes
     * through {@link CredentialVault} because the queue is the listener's
     * business as much as the credentials are, and the app's private files are
     * not a place to leave it in the open.
     */
    private static final String PLAYBACK_KEY = "playback";

    /** How often a playing snapshot is written while nothing else changes. */
    private static final long PERSIST_EVERY_MS = 5_000;

    /** How long a persisted snapshot is worth coming back to. */
    private static final long PERSIST_FRESH_MS = 7L * 24 * 60 * 60 * 1000;

    /**
     * How much of the track playing is kept ahead of the playhead: at least
     * {@link #MIN_BUFFER_MS} and at most {@link #MAX_BUFFER_MS}. The phone this
     * was measured on fetched about 180 KB/s from a real server — around 4.5
     * seconds of a 320 kbps file per second of audio — so a few seconds of
     * buffer (Media3's default) runs dry on the first hiccup, while half a
     * minute rides one out. {@link #BUFFER_FOR_PLAYBACK_MS} is deliberately
     * short: one tap of the play button should sound, not wait for a buffer.
     */
    private static final int MIN_BUFFER_MS = 30_000;
    private static final int MAX_BUFFER_MS = 120_000;
    private static final int BUFFER_FOR_PLAYBACK_MS = 2_500;
    private static final int BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS = 5_000;

    /**
     * How far ahead the track playing must be buffered before the next one is
     * fetched into the cache. Below this, the network is the playing track's.
     */
    private static final long SPARE_AHEAD_MS = 20_000;

    /**
     * Whether the track playing is buffered far enough ahead to spare the
     * bandwidth. Written on the main thread, read by the prefetcher: ExoPlayer
     * answers only on the thread that made it, so the prefetcher must not ask
     * it — it reads this instead.
     */
    private volatile boolean spare;

    private final PlaybackCache audio;

    private SleevePlayer(Context context) {
        this.context = context.getApplicationContext();
        this.audio = PlaybackCache.get(this.context);

        AudioAttributes audioAttributes = new AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                .build();
        // Which decoder a track goes to is the phone's to choose. The choice is
        // logged (a codec's name is not a credential) because a phone whose
        // audio decoder cannot be created is something this app has to be able
        // to see: the file it is given is a plain MP3 mirror, not the lossless
        // original, and a decoder that dies on it dies before a sound is made.
        MediaCodecSelector decoders = (mimeType, secure, tunneling) -> {
            java.util.List<MediaCodecInfo> infos =
                    MediaCodecSelector.DEFAULT.getDecoderInfos(mimeType, secure, tunneling);
            StringBuilder names = new StringBuilder();
            for (MediaCodecInfo info : infos) {
                if (names.length() > 0) {
                    names.append(", ");
                }
                names.append(info.name);
            }
            Log.i(TAG, "decoders for " + mimeType + ": " + names);
            return infos;
        };
        // The asynchronous adapter is what Media3 picks by default on this API
        // level: it hands the codec a callback thread of its own. Sleeve's
        // player is synchronous everywhere else, and the synchronous adapter is
        // the older, far more widely exercised path — so it is the one asked for.
        DefaultRenderersFactory renderers = new DefaultRenderersFactory(this.context)
                .setMediaCodecSelector(decoders)
                .setEnableDecoderFallback(true)
                .forceDisableMediaCodecAsynchronousQueueing();
        this.player = new ExoPlayer.Builder(this.context, renderers)
                .setAudioAttributes(audioAttributes, /* handleAudioFocus */ true)
                .setHandleAudioBecomingNoisy(true)
                .setWakeMode(C.WAKE_MODE_NETWORK)
                // Every stream the player opens goes through the disk cache
                // first: what was played once is played again from the phone.
                .setMediaSourceFactory(
                        new DefaultMediaSourceFactory(this.audio.streamFactory()))
                .setLoadControl(new DefaultLoadControl.Builder()
                        .setBufferDurationsMs(
                                MIN_BUFFER_MS,
                                MAX_BUFFER_MS,
                                BUFFER_FOR_PLAYBACK_MS,
                                BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS)
                        .setPrioritizeTimeOverSizeThresholds(true)
                        .build())
                .build();
        this.player.setShuffleModeEnabled(false);
        this.player.addListener(this);

        PendingIntent open = PendingIntent.getActivity(
                this.context,
                0,
                new Intent(this.context, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        this.session = new MediaSession.Builder(this.context, player)
                .setId("sleeve")
                .setSessionActivity(open)
                .setBitmapLoader(new CacheBitmapLoader(new DataSourceBitmapLoader(this.context)))
                .build();
    }

    /** The process's player, made on first use. UI thread. */
    static synchronized SleevePlayer get(Context context) {
        if (instance == null) {
            instance = new SleevePlayer(context);
        }
        return instance;
    }

    /** The process's player, or null when there is none yet (nothing played). */
    static synchronized SleevePlayer peek() {
        return instance;
    }

    MediaSession session() {
        return session;
    }

    /**
     * Carries out one plan from the app.
     *
     * <p>Called on the UI thread. Nothing here logs a plan: the stream and
     * cover URLs in it carry the listener's credentials.
     */
    void apply(JSONObject plan) {
        if (plan == null || plan.optInt("v", 0) != PROTOCOL) {
            return;
        }
        if (plan.optBoolean("clear", false)) {
            items = new JSONArray();
            cursor = 0;
            repeating("off");
            playing = false;
            player.clearMediaItems();
            player.stop();
            audio.stopPrefetch();
            forgetSnapshot();
            publish();
            return;
        }

        rev = plan.optLong("rev", rev);
        int cursor = Math.max(0, plan.optInt("cursor", 0));
        this.cursor = cursor;
        playing = plan.optBoolean("playing", false);
        shuffle = plan.optBoolean("shuffle", shuffle);
        repeating(plan.optString("repeat", repeat));

        JSONArray sent = plan.optJSONArray("items");
        if (sent != null) {
            // A new queue, a new order: the plan's items are the whole
            // playlist, in the order the reducer put them in.
            items = sent;
            player.setMediaItems(mediaItems(sent), Math.min(cursor, Math.max(0, sent.length() - 1)), 0);
            player.prepare();
        } else if (player.getMediaItemCount() > 0
                && cursor != player.getCurrentMediaItemIndex()) {
            player.seekTo(cursor, 0);
        }

        if (plan.has("seekMs")) {
            player.seekTo(Math.max(0, plan.optLong("seekMs", 0)));
        }
        if (player.getPlaybackState() == Player.STATE_IDLE && player.getMediaItemCount() > 0) {
            player.prepare();
        }
        player.setPlayWhenReady(playing);
        persistNow();
        tickPersist();
    }

    private void repeating(String mode) {
        repeat = mode;
        player.setRepeatMode(switch (mode) {
            case "all" -> Player.REPEAT_MODE_ALL;
            case "one" -> Player.REPEAT_MODE_ONE;
            default -> Player.REPEAT_MODE_OFF;
        });
    }

    private static java.util.List<MediaItem> mediaItems(JSONArray items) {
        java.util.List<MediaItem> list = new java.util.ArrayList<>(items.length());
        for (int i = 0; i < items.length(); i++) {
            JSONObject item = items.optJSONObject(i);
            if (item == null) {
                continue;
            }
            String url = item.optString("url", "");
            String art = item.optString("art", "");
            // How long the track is, for the stream the host decodes: a WAV
            // says how many bytes of PCM it has, and a seek needs to know how
            // long the whole thing is. It is a fragment, so it never reaches
            // the server — and the cache key the app gave the track is what
            // names it on disk, not the URL.
            long durationMs = item.optLong("durationMs", 0);
            if (durationMs > 0) {
                url = url + "#dm=" + durationMs;
            }
            // The key this track's audio is cached under. The app made it from
            // the track and the format; it is not the URL, which carries the
            // credentials — and the cache keeps its keys in file names.
            String key = item.optString("ck", "");
            MediaMetadata.Builder metadata = new MediaMetadata.Builder()
                    .setTitle(item.optString("title", ""))
                    .setArtist(item.optString("artist", ""))
                    .setAlbumTitle(item.optString("album", ""));
            if (!art.isEmpty()) {
                metadata.setArtworkUri(Uri.parse(art));
            }
            MediaItem.Builder media = new MediaItem.Builder()
                    .setMediaId(item.optString("id", ""))
                    .setUri(url)
                    .setMediaMetadata(metadata.build());
            if (!key.isEmpty()) {
                media.setCustomCacheKey(key);
            }
            list.add(media.build());
        }
        return list;
    }

    /**
     * Fetches the beginning of the next track into the cache while this one
     * plays, so pressing "next" on a weak network starts at once instead of
     * waiting for the server.
     *
     * <p>It waits until the track playing is buffered far enough ahead
     * ({@link #SPARE_AHEAD_MS}) that the network can spare the bandwidth, and
     * it is capped at {@link PlaybackCache#PREFETCH_BYTES}. A prefetch never
     * touches playback: whatever goes wrong is the cache's to swallow.
     */
    private void prefetchNext() {
        int next = player.getCurrentMediaItemIndex() + 1;
        if (next >= items.length()) {
            if (!"all".equals(repeat) || items.length() == 0) {
                audio.stopPrefetch();
                return;
            }
            next = 0;
        }
        JSONObject item = items.optJSONObject(next);
        if (item == null) {
            audio.stopPrefetch();
            return;
        }
        audio.prefetch(item.optString("ck", ""), item.optString("url", ""), () -> spare);
    }

    /**
     * Notes whether the track playing is buffered far enough ahead to spare
     * the bandwidth. Main thread only — this is where the player is asked.
     */
    private void noteBuffer() {
        spare = player.getPlaybackState() == Player.STATE_READY
                && player.getTotalBufferedDuration() >= SPARE_AHEAD_MS;
    }

    /** What the system's controls know: the track, and where playback is. */
    @Override
    public void onEvents(Player player, Player.Events events) {
        if (events.containsAny(
                Player.EVENT_IS_PLAYING_CHANGED,
                Player.EVENT_MEDIA_ITEM_TRANSITION,
                Player.EVENT_PLAYBACK_STATE_CHANGED,
                Player.EVENT_POSITION_DISCONTINUITY,
                Player.EVENT_PLAY_WHEN_READY_CHANGED,
                Player.EVENT_TIMELINE_CHANGED)) {
            publish();
            persistThrottled();
        }
        // A new track is next: fetch its beginning while this one plays.
        noteBuffer();
        if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_TIMELINE_CHANGED)) {
            prefetchNext();
        }
    }

    /**
     * A track the server will not serve (a broken upload: the queue marks it
     * unplayable) is stepped over, as the queue steps over it, so a bad row
     * never stops the music.
     */
    @Override
    public void onPlayerError(PlaybackException error) {
        Log.w(TAG, "playback error: " + error.getErrorCodeName());
        if (player.hasNextMediaItem()) {
            player.seekToNextMediaItem();
            player.prepare();
            player.setPlayWhenReady(playing);
        } else {
            player.stop();
        }
        publish();
    }

    /** Whether the player means to be sounding: what the reducer's flag is. */
    private boolean intendsToPlay() {
        int state = player.getPlaybackState();
        return player.getPlayWhenReady()
                && state != Player.STATE_IDLE
                && state != Player.STATE_ENDED;
    }

    /** What the app hears while this plays. */
    void publish() {
        SleevePlayer.send(state());
        poll();
    }

    JSONObject state() {
        JSONObject state = new JSONObject();
        try {
            long duration = player.getDuration();
            state.put("v", PROTOCOL);
            state.put("playing", intendsToPlay());
            state.put("sounding", player.isPlaying());
            state.put("cursor", player.getMediaItemCount() > 0 ? player.getCurrentMediaItemIndex() : -1);
            state.put("positionMs", Math.max(0, player.getCurrentPosition()));
            state.put("durationMs", duration == C.TIME_UNSET ? 0 : Math.max(0, duration));
            state.put("buffering", player.getPlaybackState() == Player.STATE_BUFFERING);
        } catch (JSONException e) {
            Log.w(TAG, "state: " + e);
        }
        return state;
    }

    /** The state of a player with no queue: nothing plays, nothing sounds. */
    static JSONObject idle() {
        JSONObject state = new JSONObject();
        try {
            state.put("v", PROTOCOL);
            state.put("playing", false);
            state.put("sounding", false);
            state.put("cursor", -1);
            state.put("positionMs", 0);
            state.put("durationMs", 0);
            state.put("buffering", false);
        } catch (JSONException e) {
            Log.w(TAG, "idle: " + e);
        }
        return state;
    }

    /** What the app opens on: the queue it left playing, and where it is. */
    JSONObject snapshot() {
        JSONObject hello = new JSONObject();
        try {
            hello.put("v", PROTOCOL);
            if (player.getMediaItemCount() == 0) {
                return hello;
            }
            long duration = player.getDuration();
            hello.put("rev", rev);
            hello.put("items", items);
            hello.put("cursor", player.getCurrentMediaItemIndex());
            hello.put("repeat", repeat);
            hello.put("shuffle", shuffle);
            hello.put("playing", intendsToPlay());
            hello.put("positionMs", Math.max(0, player.getCurrentPosition()));
            hello.put("durationMs", duration == C.TIME_UNSET ? 0 : Math.max(0, duration));
        } catch (JSONException e) {
            Log.w(TAG, "snapshot: " + e);
        }
        return hello;
    }

    /** Tells the app where playback is, only while a screen is there to hear. */
    private void poll() {
        if (polling) {
            return;
        }
        polling = true;
        main.postDelayed(new Runnable() {
            @Override
            public void run() {
                if (!PlayerBridge.hasView()) {
                    polling = false;
                    return;
                }
                SleevePlayer.send(state());
                main.postDelayed(this, 400);
            }
        }, 400);
    }

    /**
     * Keeps the queue and the position on disk while the music goes on, so a
     * process the system kills can be opened again where it stopped.
     *
     * <p>Only while something is loaded: a queue that was never sent has
     * nothing to remember. The write is throttled — position moves every tick,
     * and a queue is worth restoring to within a few seconds, not to the
     * millisecond.
     */
    private void persistThrottled() {
        long now = android.os.SystemClock.elapsedRealtime();
        if (lastPersist != 0 && now - lastPersist < PERSIST_EVERY_MS / 2) {
            return;
        }
        persistNow();
    }

    /** Writes the snapshot through the encrypted store. */
    private void persistNow() {
        try {
            if (items.length() == 0 || player.getMediaItemCount() == 0) {
                forgetSnapshot();
                return;
            }
            JSONArray kept = new JSONArray();
            for (int i = 0; i < items.length(); i++) {
                JSONObject item = items.optJSONObject(i);
                if (item == null) {
                    continue;
                }
                // The stream and cover URLs carry the listener's credentials:
                // the app rebuilds them from the connection when it comes back,
                // so they are never written down.
                JSONObject copy = new JSONObject();
                for (String field : KEPT_FIELDS) {
                    if (item.has(field)) {
                        copy.put(field, item.opt(field));
                    }
                }
                kept.put(copy);
            }
            JSONObject snapshot = new JSONObject();
            snapshot.put("rev", rev);
            snapshot.put("items", kept);
            snapshot.put(
                    "cursor",
                    player.getMediaItemCount() > 0 ? player.getCurrentMediaItemIndex() : cursor);
            snapshot.put("repeat", repeat);
            snapshot.put("shuffle", shuffle);
            snapshot.put("positionMs", Math.max(0, player.getCurrentPosition()));
            long duration = player.getDuration();
            snapshot.put("durationMs", duration == C.TIME_UNSET ? 0 : Math.max(0, duration));
            snapshot.put("savedAt", System.currentTimeMillis());
            CredentialVault.save(context, PLAYBACK_KEY, snapshot.toString());
            lastPersist = android.os.SystemClock.elapsedRealtime();
        } catch (Exception e) {
            Log.w(TAG, "persist: " + e.getClass().getSimpleName());
        }
    }

    /**
     * Writes the snapshot every few seconds while the player holds a queue.
     *
     * <p>A background playback moves its position without the player emitting
     * anything for it (a screen is not watching), so the position is written on
     * a clock of its own rather than on events.
     */
    private void tickPersist() {
        if (ticking) {
            return;
        }
        ticking = true;
        main.postDelayed(new Runnable() {
            @Override
            public void run() {
                if (!ticking) {
                    return;
                }
                if (player.getMediaItemCount() == 0) {
                    ticking = false;
                    return;
                }
                // On a clock of its own: while a track plays nothing else
                // tells this class how far ahead the buffer has got.
                noteBuffer();
                persistNow();
                main.postDelayed(this, PERSIST_EVERY_MS);
            }
        }, PERSIST_EVERY_MS);
    }

    /** Forgets the snapshot: the queue was cleared. */
    private void forgetSnapshot() {
        CredentialVault.clear(context, PLAYBACK_KEY);
        lastPersist = 0;
    }

    /** The queue this process left, when there is no live player to ask. */
    private static JSONObject restored(Context context) {
        JSONObject hello = new JSONObject();
        try {
            hello.put("v", PROTOCOL);
            String sealed = CredentialVault.load(context, PLAYBACK_KEY);
            if (sealed == null) {
                return hello;
            }
            JSONObject snapshot = new JSONObject(sealed);
            JSONArray kept = snapshot.optJSONArray("items");
            if (kept == null || kept.length() == 0) {
                return hello;
            }
            long savedAt = snapshot.optLong("savedAt", 0);
            if (savedAt > 0 && System.currentTimeMillis() - savedAt > PERSIST_FRESH_MS) {
                return hello;
            }
            hello.put("rev", snapshot.optLong("rev", 1));
            hello.put("items", kept);
            hello.put("cursor", snapshot.optInt("cursor", 0));
            hello.put("repeat", snapshot.optString("repeat", "off"));
            hello.put("shuffle", snapshot.optBoolean("shuffle", false));
            // Nothing is sounding: a restored queue is shown where it stopped,
            // and it plays again when the listener asks it to.
            hello.put("playing", false);
            hello.put("restored", true);
            hello.put("positionMs", snapshot.optLong("positionMs", 0));
            hello.put("durationMs", snapshot.optLong("durationMs", 0));
        } catch (Exception e) {
            Log.w(TAG, "restored: " + e.getClass().getSimpleName());
        }
        return hello;
    }

    /**
     * What the app opens on: the live player's queue when this process has
     * one, else the queue the last process left.
     */
    static JSONObject snapshotFor(Context context) {
        SleevePlayer player = peek();
        if (player != null) {
            JSONObject live = player.snapshot();
            if (live.has("items")) {
                return live;
            }
        }
        return restored(context);
    }

    private static void send(JSONObject state) {
        PlayerBridge.publish(state);
    }

    /** Stops the player and gives the session up (the service is going). */
    void release() {
        main.removeCallbacksAndMessages(null);
        polling = false;
        ticking = false;
        audio.stopPrefetch();
        player.removeListener(this);
        session.release();
        player.release();
        synchronized (SleevePlayer.class) {
            if (instance == this) {
                instance = null;
            }
        }
    }

    Context context() {
        return context;
    }
}
