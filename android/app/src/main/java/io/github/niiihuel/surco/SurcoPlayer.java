package io.github.niiihuel.surco;

import android.os.Looper;

import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.Player;
import androidx.media3.common.SimpleBasePlayer;
import androidx.media3.common.util.UnstableApi;

import com.google.common.collect.ImmutableList;
import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.Objects;

/** Mirrors the Rust engine's state into Media3 and forwards the system's commands back to it. */
@OptIn(markerClass = UnstableApi.class)
final class SurcoPlayer extends SimpleBasePlayer {

    private String trackId;
    private String title;
    private String artist;
    private String album;
    private String artworkUrl;
    private byte[] artwork;
    // "trackId\nurl" the artwork bytes belong to, so a late artwork delivery cannot attach to the wrong track.
    private String artworkFor;
    private long durationMs;
    private long elapsedMs;
    private boolean playing;

    SurcoPlayer() {
        super(Looper.getMainLooper());
    }

    /** Applies a snapshot published by the engine (see the JSON shape in SurcoMedia.publish). */
    void apply(JSONObject snapshot) throws JSONException {
        JSONObject track = snapshot.isNull("track") ? null : snapshot.getJSONObject("track");
        String newId = track == null ? null : track.getString("id");
        String newTitle = track == null ? null : track.getString("title");
        String newArtist = track == null ? null : track.getString("artist");
        String newAlbum = track == null || track.isNull("album") ? null : track.getString("album");
        String newArtworkUrl = track == null || track.isNull("artwork_url") ? null : track.getString("artwork_url");

        if (!Objects.equals(trackId, newId) || !Objects.equals(artworkUrl, newArtworkUrl)) {
            if (!(String.valueOf(newId) + "\n" + newArtworkUrl).equals(artworkFor)) artwork = null;
        }

        trackId = newId;
        title = newTitle;
        artist = newArtist;
        album = newAlbum;
        artworkUrl = newArtworkUrl;
        durationMs = Math.round(snapshot.getDouble("duration") * 1000);
        elapsedMs = Math.round(snapshot.getDouble("elapsed") * 1000);
        playing = snapshot.getDouble("rate") > 0;
        invalidateState();
    }

    /** Stores artwork only if it still belongs to the current track and URL. */
    void artwork(String id, String url, byte[] bytes) {
        if (trackId == null || !trackId.equals(id) || !Objects.equals(artworkUrl, url)) return;
        artwork = bytes;
        artworkFor = id + "\n" + url;
        invalidateState();
    }

    boolean isPlayingNow() {
        return trackId != null && playing;
    }

    @Override
    protected State getState() {
        if (trackId == null) {
            return new State.Builder()
                    .setAvailableCommands(Commands.EMPTY)
                    .setPlaybackState(STATE_IDLE)
                    .setPlaylist(ImmutableList.of())
                    .build();
        }

        MediaMetadata.Builder metadata = new MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(artist)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC);
        if (album != null) metadata.setAlbumTitle(album);
        if (artwork != null) metadata.setArtworkData(artwork, MediaMetadata.PICTURE_TYPE_FRONT_COVER);

        MediaItem item = new MediaItem.Builder()
                .setMediaId(trackId)
                .setMediaMetadata(metadata.build())
                .build();
        MediaItemData data = new MediaItemData.Builder(trackId)
                .setMediaItem(item)
                .setDurationUs(durationMs > 0 ? durationMs * 1000 : C.TIME_UNSET)
                .build();

        Commands.Builder commands = new Commands.Builder().addAll(
                COMMAND_PLAY_PAUSE,
                COMMAND_SEEK_TO_NEXT,
                COMMAND_SEEK_TO_PREVIOUS,
                COMMAND_GET_CURRENT_MEDIA_ITEM,
                COMMAND_GET_METADATA,
                COMMAND_GET_TIMELINE);
        if (durationMs > 0) commands.add(COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM);

        return new State.Builder()
                .setAvailableCommands(commands.build())
                .setPlaylist(ImmutableList.of(data))
                .setCurrentMediaItemIndex(0)
                .setPlaybackState(STATE_READY)
                .setPlayWhenReady(playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
                .setContentPositionMs(PositionSupplier.getExtrapolating(elapsedMs, playing ? 1f : 0f))
                .build();
    }

    @Override
    protected ListenableFuture<?> handleSetPlayWhenReady(boolean playWhenReady) {
        playing = playWhenReady;
        SurcoMedia.userCommand();
        SurcoMedia.send(playWhenReady ? 1 : 2, 0);
        invalidateState();
        return Futures.immediateVoidFuture();
    }

    @Override
    protected ListenableFuture<?> handleSeek(int mediaItemIndex, long positionMs, @Player.Command int seekCommand) {
        SurcoMedia.userCommand();
        switch (seekCommand) {
            case COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM:
                elapsedMs = positionMs;
                SurcoMedia.send(6, positionMs / 1000.0);
                invalidateState();
                break;
            case COMMAND_SEEK_TO_NEXT:
            case COMMAND_SEEK_TO_NEXT_MEDIA_ITEM:
                SurcoMedia.send(4, 0);
                break;
            // The engine restarts the track itself when it is past its first seconds.
            case COMMAND_SEEK_TO_PREVIOUS:
            case COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM:
                SurcoMedia.send(5, 0);
                break;
            default:
                break;
        }
        return Futures.immediateVoidFuture();
    }
}
