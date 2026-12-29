package top.pingfury.sleeve;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import android.util.Log;

import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Sleeve's encrypted store: a few opaque strings, each one sealed with an
 * AES-GCM key that lives in the Android Keystore and never leaves it.
 *
 * <p>The app in {@code crates/sleeve-ui} decides what a value <em>is</em>
 * (the server connection, the playback snapshot); this class only keeps it so
 * that a copy of Sleeve's private files — a backup, a rooted shell, an
 * extracted APK's data — holds ciphertext rather than an API key. The key
 * itself is per install, per app, and cannot be read out of the Keystore even
 * by this app: it can only ask the Keystore to encrypt and decrypt.
 *
 * <p>Each value is stored as base64 of {@code iv || ciphertext} under its key
 * in a private SharedPreferences file. A record that cannot be decrypted (the
 * key was invalidated by a lock-screen change or a restore onto another
 * device) is dropped rather than thrown, and the app asks for the connection
 * again — the same state as a first start.
 *
 * <p>Nothing here logs a value: a log line names the store, never what is in
 * it.
 */
final class CredentialVault {
    private static final String TAG = "Sleeve";
    private static final String PREFS = "sleeve_vault";
    private static final String KEYSTORE = "AndroidKeyStore";
    private static final String ALIAS = "sleeve.vault.v1";
    private static final String TRANSFORMATION = "AES/GCM/NoPadding";
    private static final int GCM_TAG_BITS = 128;
    private static final int IV_BYTES = 12;

    private CredentialVault() {}

    /** The value stored under {@code key}, or null when there is none to read. */
    static String load(Context context, String key) {
        SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        String stored = prefs.getString(key, null);
        if (stored == null) {
            return null;
        }
        try {
            return decrypt(stored);
        } catch (Exception e) {
            // Unreadable: the key is gone or the bytes are not ours. The entry
            // is dropped so the app goes back to "not configured" instead of
            // failing on every start.
            Log.w(TAG, "vault: dropped an unreadable entry (" + e.getClass().getSimpleName() + ")");
            prefs.edit().remove(key).apply();
            return null;
        }
    }

    /** Seals {@code value} under {@code key}. False when the Keystore refused. */
    static boolean save(Context context, String key, String value) {
        try {
            String sealed = encrypt(value);
            SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
            return prefs.edit().putString(key, sealed).commit();
        } catch (Exception e) {
            Log.w(TAG, "vault: could not seal a value (" + e.getClass().getSimpleName() + ")");
            return false;
        }
    }

    /** Forgets the entry under {@code key}. True when it is gone. */
    static boolean clear(Context context, String key) {
        SharedPreferences prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        return prefs.edit().remove(key).commit();
    }

    private static String encrypt(String value) throws Exception {
        Cipher cipher = Cipher.getInstance(TRANSFORMATION);
        cipher.init(Cipher.ENCRYPT_MODE, key());
        byte[] iv = cipher.getIV();
        byte[] sealed = cipher.doFinal(value.getBytes("UTF-8"));
        byte[] joined = new byte[iv.length + sealed.length];
        System.arraycopy(iv, 0, joined, 0, iv.length);
        System.arraycopy(sealed, 0, joined, iv.length, sealed.length);
        return Base64.encodeToString(joined, Base64.NO_WRAP);
    }

    private static String decrypt(String stored) throws Exception {
        byte[] joined = Base64.decode(stored, Base64.NO_WRAP);
        if (joined.length <= IV_BYTES) {
            throw new IllegalArgumentException("not a sealed value");
        }
        byte[] iv = new byte[IV_BYTES];
        byte[] sealed = new byte[joined.length - IV_BYTES];
        System.arraycopy(joined, 0, iv, 0, IV_BYTES);
        System.arraycopy(joined, IV_BYTES, sealed, 0, sealed.length);
        Cipher cipher = Cipher.getInstance(TRANSFORMATION);
        cipher.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(GCM_TAG_BITS, iv));
        return new String(cipher.doFinal(sealed), "UTF-8");
    }

    /** The app's AES key, made on first use and kept by the Keystore. */
    private static SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance(KEYSTORE);
        store.load(null);
        if (store.containsAlias(ALIAS)) {
            return (SecretKey) store.getKey(ALIAS, null);
        }
        KeyGenerator generator =
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE);
        generator.init(new KeyGenParameterSpec.Builder(
                        ALIAS,
                        KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                // The listener may be listening to music with the screen off:
                // no lock-screen prompt stands between the app and its queue.
                .setUserAuthenticationRequired(false)
                .build());
        return generator.generateKey();
    }

    /**
     * Whether a value can be sealed at all: the Keystore is there and the key
     * is usable. Asked once while wiring the host channel, so a device whose
     * Keystore refuses every request says so in the log once rather than on
     * every save.
     */
    static boolean usable(Context context) {
        try {
            key();
            return true;
        } catch (Exception e) {
            Log.w(TAG, "vault: no Keystore key (" + e.getClass().getSimpleName() + ")");
            return false;
        }
    }
}
