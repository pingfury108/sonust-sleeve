package top.pingfury.sleeve;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;

import com.longbridge.nsh.NshView;

import org.json.JSONObject;

import java.util.Map;

/**
 * The channel between the nsh app ({@code crates/sleeve-ui}) and this Android
 * host's player ({@link SleevePlayer}, in {@link PlaybackService}).
 *
 * <p>nsh's host channel: the app calls {@code player.hello} and
 * {@code player.sync}, this host sends {@code player.state}. The names and the
 * shape of their data are the app's — see {@code crates/sleeve-ui/src/host.rs}
 * — and are versioned with it.
 */
final class PlayerBridge {
    private static final String TAG = "Sleeve";

    private static final Handler main = new Handler(Looper.getMainLooper());

    /** The running app, while a screen is there. */
    private static NshView view;
    private static Context app;

    private PlayerBridge() {}

    /** Wires a screen's app to this host. UI thread. */
    static void attach(Activity activity, NshView nshView) {
        view = nshView;
        app = activity.getApplicationContext();

        nshView.handle("player.hello", (data, reply) -> {
            // The live player when this process has one, else the queue the
            // last process left in the encrypted store: a screen rebuilt after
            // the app was killed comes back where the music was.
            Context context = app;
            reply.resolve(context == null ? empty() : SleevePlayer.snapshotFor(context));
        });

        nshView.handle("player.sync", (data, reply) -> {
            JSONObject plan = planOf(data);
            if (plan != null) {
                apply(plan);
            }
            reply.resolve(ok());
        });

        // A player that is already going (the service played on while the
        // screen was gone) starts telling the new screen where it is.
        SleevePlayer player = SleevePlayer.peek();
        if (player != null) {
            player.publish();
        }
    }

    /** The screen is going: stop sending it states. */
    static void detach(NshView nshView) {
        if (view == nshView) {
            view = null;
        }
    }

    /** Whether a screen is there to hear where playback is. */
    static boolean hasView() {
        return view != null;
    }

    /** Sends one state to the app. Any thread; it is posted to the UI thread. */
    static void publish(JSONObject state) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            NshView v = view;
            if (v != null) {
                v.send("player.state", state);
            }
            return;
        }
        main.post(() -> publish(state));
    }

    private static void apply(JSONObject plan) {
        Context context = app;
        if (context == null) {
            return;
        }
        // The service is what keeps the player in the foreground: started here,
        // while the app is on screen and the listener has just asked to play.
        context.startService(new Intent(context, PlaybackService.class));
        SleevePlayer.get(context).apply(plan);
    }

    private static JSONObject empty() {
        JSONObject hello = new JSONObject();
        try {
            hello.put("v", SleevePlayer.PROTOCOL);
        } catch (Exception ignored) {
            // A constant cannot fail to be written.
        }
        return hello;
    }

    private static JSONObject ok() {
        JSONObject answer = new JSONObject();
        try {
            answer.put("ok", true);
        } catch (Exception ignored) {
            // As above.
        }
        return answer;
    }

    /** The host channel hands JSON to a handler as plain Java objects. */
    private static JSONObject planOf(Object data) {
        if (data instanceof Map<?, ?>) {
            try {
                return new JSONObject((Map<?, ?>) data);
            } catch (Exception e) {
                android.util.Log.w(TAG, "player.sync: unreadable plan");
                return null;
            }
        }
        return null;
    }
}
