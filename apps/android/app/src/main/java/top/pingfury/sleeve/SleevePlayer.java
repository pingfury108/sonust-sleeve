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
import androidx.media3.exoplayer.ExoPlayer;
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

    private boolean polling;

    private SleevePlayer(Context context) {
        this.context = context.getApplicationContext();

        AudioAttributes audioAttributes = new AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                .build();
        this.player = new ExoPlayer.Builder(this.context)
                .setAudioAttributes(audioAttributes, /* handleAudioFocus */ true)
                .setHandleAudioBecomingNoisy(true)
                .setWakeMode(C.WAKE_MODE_NETWORK)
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
            repeating("off");
            playing = false;
            player.clearMediaItems();
            player.stop();
            publish();
            return;
        }

        rev = plan.optLong("rev", rev);
        int cursor = Math.max(0, plan.optInt("cursor", 0));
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
            MediaMetadata.Builder metadata = new MediaMetadata.Builder()
                    .setTitle(item.optString("title", ""))
                    .setArtist(item.optString("artist", ""))
                    .setAlbumTitle(item.optString("album", ""));
            if (!art.isEmpty()) {
                metadata.setArtworkUri(Uri.parse(art));
            }
            list.add(new MediaItem.Builder()
                    .setMediaId(item.optString("id", ""))
                    .setUri(url)
                    .setMediaMetadata(metadata.build())
                    .build());
        }
        return list;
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

    private static void send(JSONObject state) {
        PlayerBridge.publish(state);
    }

    /** Stops the player and gives the session up (the service is going). */
    void release() {
        main.removeCallbacksAndMessages(null);
        polling = false;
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
