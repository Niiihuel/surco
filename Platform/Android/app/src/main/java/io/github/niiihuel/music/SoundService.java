package io.github.niiihuel.music;

import android.content.Intent;

import androidx.annotation.OptIn;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaSessionService;

/** Keeps the music on with the screen off, and gives the system its controls. The player is {@link Sound}'s. */
@OptIn(markerClass = UnstableApi.class)
public final class SoundService extends MediaSessionService {
    @Override
    public void onCreate() {
        super.onCreate();
        // The system can start it by itself, from the button of some headphones.
        Native.start(this);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        super.onStartCommand(intent, flags, id);
        // What the system took to have its memory does not come back by itself, with nothing to play.
        return START_NOT_STICKY;
    }

    @Override
    public MediaSession onGetSession(MediaSession.ControllerInfo who) {
        return Sound.of(getApplicationContext()).session;
    }

    @Override
    public void onTaskRemoved(Intent root) {
        Sound.of(getApplicationContext()).leave();
        pauseAllPlayersAndStopSelf();
    }
}
