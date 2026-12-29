package top.pingfury.sleeve;

import android.content.Context;

import com.longbridge.nsh.NshView;

import org.json.JSONObject;

import java.util.Map;

/**
 * The app's line to the encrypted store ({@link CredentialVault}), over nsh's
 * host channel.
 *
 * <p>Three calls, one shape — the names and the data are the app's (see
 * {@code crates/sleeve-ui/src/host.rs}) and are versioned with it:
 *
 * <ul>
 *   <li>{@code vault.load} {v, key} → {v, value} — {@code value} is absent
 *       when nothing is stored under {@code key};</li>
 *   <li>{@code vault.save} {v, key, value} → {v, ok};</li>
 *   <li>{@code vault.clear} {v, key} → {v, ok}.</li>
 * </ul>
 *
 * <p>What travels through here is the server connection and the playback
 * snapshot; neither is logged, and the store holds only ciphertext.
 */
final class VaultBridge {
    private static final String TAG = "Sleeve";
    private static final int PROTOCOL = 1;

    private VaultBridge() {}

    /** Wires the encrypted store to the app. UI thread. */
    static void attach(NshView view) {
        Context context = view.getContext().getApplicationContext();
        CredentialVault.usable(context);

        view.handle("vault.load", (data, reply) -> {
            Map<?, ?> args = argsOf(data);
            String key = keyOf(args);
            JSONObject answer = new JSONObject();
            try {
                answer.put("v", PROTOCOL);
                String value = key == null ? null : CredentialVault.load(context, key);
                if (value != null) {
                    answer.put("value", value);
                }
            } catch (Exception e) {
                android.util.Log.w(TAG, "vault.load: " + e.getClass().getSimpleName());
            }
            reply.resolve(answer);
        });

        view.handle("vault.save", (data, reply) -> {
            Map<?, ?> args = argsOf(data);
            String key = keyOf(args);
            String value = args != null && args.get("value") instanceof String
                    ? (String) args.get("value")
                    : null;
            boolean ok = key != null && value != null && CredentialVault.save(context, key, value);
            reply.resolve(okOf(ok));
        });

        view.handle("vault.clear", (data, reply) -> {
            String key = keyOf(argsOf(data));
            boolean ok = key == null || CredentialVault.clear(context, key);
            reply.resolve(okOf(ok));
        });
    }

    /** The host channel hands JSON to a handler as plain Java objects. */
    private static Map<?, ?> argsOf(Object data) {
        return data instanceof Map<?, ?> ? (Map<?, ?>) data : null;
    }

    private static String keyOf(Map<?, ?> args) {
        if (args == null) {
            return null;
        }
        Object key = args.get("key");
        return key instanceof String && !((String) key).isEmpty() ? (String) key : null;
    }

    private static JSONObject okOf(boolean ok) {
        JSONObject answer = new JSONObject();
        try {
            answer.put("v", PROTOCOL);
            answer.put("ok", ok);
        } catch (Exception e) {
            android.util.Log.w(TAG, "vault: " + e.getClass().getSimpleName());
        }
        return answer;
    }
}
