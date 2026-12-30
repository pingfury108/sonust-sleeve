package top.pingfury.sleeve;

import android.content.Context;

import com.longbridge.nsh.NshView;

import org.json.JSONObject;

/**
 * The app's line to the audio on disk ({@link PlaybackCache}), over nsh's
 * host channel.
 *
 * <p>Two calls, one shape — the names and the data are the app's (see
 * {@code crates/sleeve-ui/src/host.rs}) and are versioned with it:
 *
 * <ul>
 *   <li>{@code cache.stats} {v} → {v, bytes, entries};</li>
 *   <li>{@code cache.clear} {v} → {v, ok}.</li>
 * </ul>
 *
 * <p>Only the settings page asks: the rest of the app never shows a size, a
 * bitrate or a buffer. Nothing here logs a key or a URL.
 */
final class CacheBridge {
    private static final String TAG = "Sleeve";
    private static final int PROTOCOL = 1;

    private CacheBridge() {}

    /** Wires the cache to the app. UI thread. */
    static void attach(NshView view) {
        Context context = view.getContext().getApplicationContext();

        view.handle("cache.stats", (data, reply) -> {
            JSONObject answer = new JSONObject();
            try {
                PlaybackCache cache = PlaybackCache.get(context);
                answer.put("v", PROTOCOL);
                answer.put("bytes", cache.bytes());
                answer.put("entries", cache.entries());
            } catch (Exception e) {
                android.util.Log.w(TAG, "cache.stats: " + e.getClass().getSimpleName());
            }
            reply.resolve(answer);
        });

        view.handle("cache.clear", (data, reply) -> {
            boolean ok = false;
            try {
                PlaybackCache.get(context).clear();
                ok = true;
            } catch (Exception e) {
                android.util.Log.w(TAG, "cache.clear: " + e.getClass().getSimpleName());
            }
            JSONObject answer = new JSONObject();
            try {
                answer.put("v", PROTOCOL);
                answer.put("ok", ok);
            } catch (Exception e) {
                android.util.Log.w(TAG, "cache.clear: " + e.getClass().getSimpleName());
            }
            reply.resolve(answer);
        });
    }
}
