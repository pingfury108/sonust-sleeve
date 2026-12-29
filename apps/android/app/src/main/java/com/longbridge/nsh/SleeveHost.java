package com.longbridge.nsh;

import android.app.Activity;

/**
 * What Sleeve's own activity needs from the nsh runtime that the runtime keeps
 * package-private for its own {@link AppActivity}.
 *
 * <p>It lives in this package on purpose: the members it calls — standalone
 * limits, owning the system bars, the edge-to-edge setup and the system bar
 * colours — are exactly the ones the runtime's own activity calls when it runs
 * a Rust app, and the runtime does not publish them for host apps. Everything
 * called here is public API of the runtime otherwise ({@link NshView} and its
 * {@code runRustApp}, {@code send} and {@code handle}).
 */
public final class SleeveHost {
    private SleeveHost() {}

    /**
     * Makes the view that shows Sleeve: an app on its own (no sandbox limits),
     * whose system bars follow the app's appearance, and whose media controls
     * belong to the Android host rather than to nsh's own session.
     */
    public static NshView view(Activity activity) {
        NshView view = new NshView(new android.content.MutableContextWrapper(activity));
        view.useStandaloneLimits();
        view.ownSystemBars();
        // The service in this app owns the MediaSession, the notification and
        // the lock screen controls: they have to outlive the screen.
        view.setMediaSessionEnabled(false);
        return view;
    }

    /** Draws edge to edge, as nsh's own activities do. */
    public static void edgeToEdge(Activity activity) {
        DevActivity.edgeToEdge(activity);
    }

    /** Re-applies the system bar colours after a configuration change. */
    public static void systemBars(Activity activity, NshView view) {
        DevActivity.systemBars(activity);
        if (view != null) view.mounter().applySystemBars();
    }
}
