package top.pingfury.sleeve;

import androidx.annotation.Nullable;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaSessionService;

/**
 * The service that keeps Sleeve playing when the app is not on screen.
 *
 * <p>Media3's {@link MediaSessionService} does the work: it holds the
 * {@link MediaSession} of {@link SleevePlayer}, publishes the MediaStyle
 * notification with the track's sleeve, title and artist and the play/pause,
 * previous and next buttons, puts the service in the foreground while music
 * plays (so Android may not stop it for being in the background), and receives
 * the media keys.
 *
 * <p>What it must not do is decide what plays: the queue is the app's, and the
 * plan it sent here is carried out as it stands.
 */
@UnstableApi
public final class PlaybackService extends MediaSessionService {
    private SleevePlayer player;

    @Override
    public void onCreate() {
        super.onCreate();
        player = SleevePlayer.get(this);
        addSession(player.session());
    }

    @Nullable
    @Override
    public MediaSession onGetSession(MediaSession.ControllerInfo controllerInfo) {
        return player == null ? null : player.session();
    }

    @Override
    public void onDestroy() {
        super.onDestroy();
        if (player != null) {
            // The screen may still be there, showing a playback that just
            // ended: it is told, so it does not sit on a stale play button.
            PlayerBridge.publish(SleevePlayer.idle());
            player.release();
            player = null;
        }
    }
}
