package io.github.niiihuel.music;

import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;

import androidx.annotation.OptIn;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.ForwardingPlayer;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.datasource.DefaultDataSource;
import androidx.media3.datasource.okhttp.OkHttpDataSource;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.session.MediaController;
import androidx.media3.session.MediaSession;
import androidx.media3.session.SessionToken;

import com.google.common.util.concurrent.ListenableFuture;

import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

import okhttp3.Dns;

/**
 * The player: ExoPlayer, with the phone's own Widevine, and the session that the lock screen reads. It
 * plays one song and has at most the next one ready. All of it is for the UI thread.
 */
@OptIn(markerClass = UnstableApi.class)
final class Sound implements Player.Listener {
    // What it says of a song. The numbers are those of musicHeard.
    private static final int BUFFERING = 0, READY = 1, PLAYING = 2, PAUSED = 3, POSITION = 4, ADVANCED = 5,
            ENDED = 6, FAILED = 7, NEXT = 8, PREVIOUS = 9;

    private static Sound only;

    final MediaSession session;
    private final ExoPlayer player;
    private final Context app;
    private ListenableFuture<MediaController> bound;
    private final Runnable tick = this::tick;

    static Sound of(Context app) {
        if (only == null) only = new Sound(app);
        return only;
    }

    private Sound(Context app) {
        this.app = app;
        AudioAttributes music = new AudioAttributes.Builder().setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).setUsage(C.USAGE_MEDIA).build();
        OkHttpDataSource.Factory web = new OkHttpDataSource.Factory(new Families(Dns.SYSTEM));
        player = new ExoPlayer.Builder(app)
                .setMediaSourceFactory(new DefaultMediaSourceFactory(new DefaultDataSource.Factory(app, web)))
                .setAudioAttributes(music, true)
                .setHandleAudioBecomingNoisy(true)
                // The next song has to come with the screen off.
                .setWakeMode(C.WAKE_MODE_NETWORK)
                .build();
        player.addListener(this);
        PendingIntent open = PendingIntent.getActivity(app, 0, new Intent(app, MusicActivity.class), PendingIntent.FLAG_IMMUTABLE);
        session = new MediaSession.Builder(app, new Buttons(player)).setSessionActivity(open).build();
    }

    /** The service lives as long as something is connected to it, and comes to the front as it plays. */
    private void serve() {
        if (bound != null) return;
        bound = new MediaController.Builder(app, new SessionToken(app, new ComponentName(app, SoundService.class)))
                .setListener(new MediaController.Listener() {
                    @Override
                    public void onDisconnected(MediaController gone) {
                        bound = null;
                    }
                })
                .buildAsync();
    }

    /** The listener threw the app away. */
    void leave() {
        player.pause();
        if (bound != null) MediaController.releaseFuture(bound);
        bound = null;
    }

    void load(long id, boolean next, String url, String license, String headers, String name, String artist,
            String album, String cover, long position, boolean play) {
        Map<String, String> with = new HashMap<>();
        String[] parts = headers.split("\n");
        for (int i = 0; i + 1 < parts.length; i += 2) with.put(parts[i], parts[i + 1]);
        // Nothing locks what comes without a license.
        MediaItem.DrmConfiguration lock = license.isEmpty() ? null
                : new MediaItem.DrmConfiguration.Builder(C.WIDEVINE_UUID)
                        .setLicenseUri(license)
                        .setLicenseRequestHeaders(with)
                        .build();
        MediaItem song = new MediaItem.Builder()
                .setMediaId(Long.toString(id))
                .setUri(url)
                .setDrmConfiguration(lock)
                .setMediaMetadata(new MediaMetadata.Builder()
                        .setTitle(name)
                        .setArtist(artist)
                        .setAlbumTitle(album)
                        .setArtworkUri(cover.isEmpty() ? null : Uri.parse(cover))
                        .build())
                .build();
        if (next) {
            order(0, 0);
            // Without a song there is nothing to follow.
            if (player.getMediaItemCount() == 1) player.addMediaItem(song);
            return;
        }
        serve();
        player.setMediaItem(song, position);
        player.setPlayWhenReady(play);
        player.prepare();
    }

    boolean isPlaying() {
        return player.isPlaying();
    }

    void order(int what, long number) {
        switch (what) {
            case 0:
                int after = player.getCurrentMediaItemIndex() + 1;
                if (player.getMediaItemCount() > after) player.removeMediaItems(after, player.getMediaItemCount());
                break;
            case 1:
                serve();
                player.play();
                break;
            case 2:
                player.pause();
                break;
            case 3:
                player.seekTo(number);
                say(POSITION, number);
                break;
            case 4:
                player.setVolume(number / 1000f);
                break;
            default:
                break;
        }
    }

    private void say(int what, long number) {
        MediaItem song = player.getCurrentMediaItem();
        if (song != null) Native.heard(Long.parseLong(song.mediaId), what, number, null);
    }

    private void tick() {
        Native.MAIN.removeCallbacks(tick);
        if (!player.isPlaying()) return;
        say(POSITION, player.getCurrentPosition());
        Native.MAIN.postDelayed(tick, 500);
    }

    private void ready() {
        say(READY, player.getDuration() == C.TIME_UNSET ? 0 : player.getDuration());
    }

    @Override
    public void onPlaybackStateChanged(int state) {
        if (state == Player.STATE_BUFFERING) say(BUFFERING, 0);
        else if (state == Player.STATE_READY) ready();
        else if (state == Player.STATE_ENDED) say(ENDED, 0);
    }

    @Override
    public void onIsPlayingChanged(boolean playing) {
        if (playing) say(PLAYING, 0);
        // Waiting for more of the song is no pause.
        else if (player.getPlaybackState() == Player.STATE_READY) say(PAUSED, 0);
        tick();
    }

    @Override
    public void onMediaItemTransition(MediaItem song, int reason) {
        if (reason != Player.MEDIA_ITEM_TRANSITION_REASON_AUTO) return;
        say(ADVANCED, 0);
        ready();
        if (player.isPlaying()) say(PLAYING, 0);
        int before = player.getCurrentMediaItemIndex();
        // Not from inside of the call that tells it.
        Native.MAIN.post(() -> {
            if (before > 0 && player.getMediaItemCount() > before) player.removeMediaItems(0, before);
        });
    }

    @Override
    public void onPlayerError(PlaybackException error) {
        MediaItem song = player.getCurrentMediaItem();
        android.util.Log.w("Music", "sound", error);
        if (song != null) Native.heard(Long.parseLong(song.mediaId), FAILED, 0, error.getErrorCodeName().getBytes(StandardCharsets.UTF_8));
    }

    /** What follows is the app's to know, so its buttons ask the app. */
    private static final class Buttons extends ForwardingPlayer {
        Buttons(Player player) {
            super(player);
        }

        @Override
        public Commands getAvailableCommands() {
            return super.getAvailableCommands().buildUpon()
                    .addAll(COMMAND_SEEK_TO_NEXT, COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, COMMAND_SEEK_TO_PREVIOUS, COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM)
                    .build();
        }

        @Override
        public boolean isCommandAvailable(int command) {
            return getAvailableCommands().contains(command);
        }

        @Override
        public void seekToNext() {
            Native.heard(0, NEXT, 0, null);
        }

        @Override
        public void seekToNextMediaItem() {
            seekToNext();
        }

        @Override
        public void seekToPrevious() {
            Native.heard(0, PREVIOUS, 0, null);
        }

        @Override
        public void seekToPreviousMediaItem() {
            seekToPrevious();
        }
    }
}
