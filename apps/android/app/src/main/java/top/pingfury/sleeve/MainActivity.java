package top.pingfury.sleeve;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;

import com.longbridge.nsh.NshView;
import com.longbridge.nsh.SleeveHost;

/**
 * Sleeve on Android: one {@link NshView} showing the app written in Rust, and
 * the host channel to the player in {@link PlaybackService}.
 *
 * <p>There is no UI here. Everything on screen is the nsh app in
 * {@code crates/sleeve-ui}; this class mounts it, keeps the system bars right
 * and wires the host channel.
 */
public final class MainActivity extends Activity {
    private static final String TAG = "Sleeve";
    private static final int NOTIFICATIONS = 1;

    private NshView view;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        SleeveHost.edgeToEdge(this);
        view = SleeveHost.view(this);
        view.setErrorListener(message -> Log.e(TAG, "nsh: " + message));
        setContentView(view);
        PlayerBridge.attach(this, view);
        VaultBridge.attach(view);
        CacheBridge.attach(view);
        view.runRustApp("nsh");
        askForNotifications();
    }

    /**
     * The playback notification is how the lock screen and the shade control
     * the music, and Android 13 asks the listener for it.
     */
    private void askForNotifications() {
        if (Build.VERSION.SDK_INT < 33) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, NOTIFICATIONS);
        }
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        SleeveHost.systemBars(this, view);
    }

    /** Android 12 and older: the app gets the back button first. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (view == null || !view.handleBack()) {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        PlayerBridge.detach(view);
        if (view != null) {
            view.destroy();
        }
        super.onDestroy();
    }
}
