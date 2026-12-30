package io.github.niiihuel.music;

import android.annotation.SuppressLint;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Looper;
import android.os.PowerManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ServiceWorkerClient;
import android.webkit.ServiceWorkerController;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import androidx.annotation.OptIn;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.Player;
import androidx.media3.common.SimpleBasePlayer;
import androidx.media3.common.util.UnstableApi;
import androidx.media3.session.MediaController;
import androidx.media3.session.MediaSession;
import androidx.media3.session.SessionToken;

import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;

/**
 * Where it sounds: the service's own site in a web view that nobody sees, which the engine drives, and the session that the lock
 * screen reads. All of it is for the UI thread.
 */
@OptIn(markerClass = UnstableApi.class)
final class Sound {
    /** Those of MusicAction. */
    private static final int TOGGLE = 0, NEXT = 1, PREVIOUS = 2, SEEK = 3;

    private static Sound only;
    private static boolean alone;

    final MediaSession session;
    private final Context app;
    private final Controls controls = new Controls();
    private final PowerManager.WakeLock awake;
    private ListenableFuture<MediaController> bound;
    private WebView web;

    static Sound of(Context app) {
        if (only == null) only = new Sound(app);
        return only;
    }

    /**
     * To be called before a web view opens. Deezer's site leaves a worker that answers for its pages with a database of its
     * own, and none of them opens any more once that one is deleted, as it is here. So it gets no worker.
     */
    static void keepAlone(Context app) {
        if (alone) return;
        alone = true;
        // One that an earlier version let in. Nothing has it open yet.
        delete(new File(app.getDataDir(), "app_webview/Default/Service Worker"));
        ServiceWorkerController.getInstance().setServiceWorkerClient(new ServiceWorkerClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebResourceRequest request) {
                return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", Collections.emptyMap(), null);
            }
        });
    }

    private static void delete(File file) {
        File[] inside = file.listFiles();
        if (inside != null) for (File one : inside) delete(one);
        file.delete();
    }

    private Sound(Context app) {
        this.app = app;
        PendingIntent open = PendingIntent.getActivity(app, 0, new Intent(app, MusicActivity.class), PendingIntent.FLAG_IMMUTABLE);
        session = new MediaSession.Builder(app, controls).setSessionActivity(open).build();
        awake = app.getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "surco:sound");
        awake.setReferenceCounted(false);
        // The headphones were taken out.
        app.registerReceiver(new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                controls.pause();
            }
        }, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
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
        controls.pause();
        if (bound != null) MediaController.releaseFuture(bound);
        bound = null;
    }

    boolean isPlaying() {
        return controls.playing;
    }

    /** What plays, which is the engine's to say. */
    @SuppressLint("WakelockTimeout")
    void show(String address, String title, String artist, String album, String cover, long position, long duration,
            boolean playing, boolean buffering) {
        if (playing) serve();
        // What comes after this song has to come with the screen off.
        if (playing || buffering) awake.acquire();
        else awake.release();
        controls.show(app, address, title, artist, album, cover, position, duration, playing, buffering);
        if (Native.activity != null) Native.activity.keepOn();
    }

    /** With 0 for its number, only closes the one that there is. */
    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    void open(long number, String address, String script, String login) {
        if (web != null) web.destroy();
        web = null;
        keepAlone(app);
        WebStorage.getInstance().deleteAllData();
        CookieManager cookies = CookieManager.getInstance();
        if (number == 0) {
            cookies.removeAllCookies(null);
            return;
        }
        WebView page = new WebView(app);
        web = page;
        // As a computer: a phone is told to get Deezer's app.
        page.layout(0, 0, 1280, 800);
        WebSettings settings = page.getSettings();
        settings.setUserAgentString("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) "
                + settings.getUserAgentString().replaceFirst(".*(Chrome/\\d+).*", "$1") + ".0.0.0 Safari/537.36");
        settings.setUseWideViewPort(true);
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setMediaPlaybackRequiresUserGesture(false);
        page.addJavascriptInterface(new Object() {
            @JavascriptInterface
            public void tell(String text) {
                Native.said(number, Native.utf8(text));
            }
        }, "surcoHost");
        page.setWebChromeClient(new WebChromeClient() {
            /** Spotify's and Apple Music's songs are locked, and the module of the phone that opens them asks first. */
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                String[] module = {PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID};
                String host = request.getOrigin().getHost();
                if (("open.spotify.com".equals(host) || "music.apple.com".equals(host)) && Arrays.equals(request.getResources(), module)) {
                    request.grant(module);
                } else {
                    request.deny();
                }
            }
        });
        page.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                return !"https".equals(request.getUrl().getScheme());
            }

            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean again) {
                put();
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                put();
            }

            // Once is enough for the script, which knows it.
            private void put() {
                page.evaluateJavascript("window.surcoTell = (text) => surcoHost.tell(text);\n" + script, null);
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
                if (request.isForMainFrame()) gone();
            }

            @Override
            public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                gone();
                return true;
            }

            private void gone() {
                Native.said(number, null);
                // Not from inside of the call that tells it.
                Native.MAIN.post(() -> {
                    if (web != page) return;
                    web = null;
                    page.destroy();
                });
            }
        });
        cookies.removeAllCookies(old -> {
            if (web != page) return;
            if (address.contains("music.apple.com") && !login.isEmpty()) {
                cookies.setCookie("https://music.apple.com/", "media-user-token=" + login + "; Domain=.music.apple.com; Path=/; Secure",
                        set -> {
                            if (web == page) page.loadUrl(address);
                        });
            } else if (login.isEmpty()) page.loadUrl(address);
            else cookies.setCookie("https://www.deezer.com/", "arl=" + login + "; Domain=.deezer.com; Path=/; Secure; HttpOnly",
                    set -> {
                        if (web == page) page.loadUrl(address);
                    });
        });
    }

    void run(String code) {
        if (web != null) web.evaluateJavascript(code, null);
    }

    /** What the system shows and presses. What follows is the app's to know, so its buttons ask the app. */
    private static final class Controls extends SimpleBasePlayer {
        private static final Player.Commands COMMANDS = new Player.Commands.Builder()
                .addAll(COMMAND_PLAY_PAUSE, COMMAND_PREPARE, COMMAND_STOP, COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, COMMAND_SEEK_TO_NEXT,
                        COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, COMMAND_SEEK_TO_PREVIOUS, COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                        COMMAND_GET_CURRENT_MEDIA_ITEM, COMMAND_GET_METADATA, COMMAND_GET_TIMELINE)
                .build();

        private State state = new State.Builder().setAvailableCommands(COMMANDS).build();
        boolean playing;
        private String lastLocalCover = "";
        private byte[] lastLocalCoverBytes;

        Controls() {
            super(Looper.getMainLooper());
        }

        void show(Context context, String address, String title, String artist, String album, String cover, long position,
                long duration, boolean playing, boolean buffering) {
            this.playing = playing;
            State.Builder shown = new State.Builder().setAvailableCommands(COMMANDS);
            if (!address.isEmpty()) {
                MediaMetadata.Builder metadata = new MediaMetadata.Builder()
                        .setTitle(title)
                        .setArtist(artist)
                        .setAlbumTitle(album);
                if (cover.startsWith("local:cover:")) {
                    if (!cover.equals(lastLocalCover)) {
                        lastLocalCover = cover;
                        String id = cover.substring("local:cover:".length());
                        File file = new File(context.getFilesDir(), "music/local-covers/" + id + ".img");
                        try {
                            lastLocalCoverBytes = file.isFile() ? Files.readAllBytes(file.toPath()) : null;
                        } catch (IOException ignored) {
                            lastLocalCoverBytes = null;
                        }
                    }
                    if (lastLocalCoverBytes != null && lastLocalCoverBytes.length > 0) {
                        metadata.setArtworkData(lastLocalCoverBytes, MediaMetadata.PICTURE_TYPE_FRONT_COVER);
                    }
                } else if (!cover.isEmpty()) {
                    metadata.setArtworkUri(Uri.parse(cover));
                }
                MediaItem song = new MediaItem.Builder().setMediaId(address).setMediaMetadata(metadata.build()).build();
                shown.setPlaylist(Collections.singletonList(new MediaItemData.Builder(address)
                                .setMediaItem(song)
                                .setIsSeekable(true)
                                .setDurationUs(duration > 0 ? duration * 1000 : C.TIME_UNSET)
                                .build()))
                        .setPlayWhenReady(playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
                        .setPlaybackState(buffering ? STATE_BUFFERING : STATE_READY)
                        .setContentPositionMs(playing && !buffering ? PositionSupplier.getExtrapolating(position, 1)
                                : PositionSupplier.getConstant(position));
            }
            state = shown.build();
            invalidateState();
        }

        @Override
        protected State getState() {
            return state;
        }

        @Override
        protected ListenableFuture<?> handleSetPlayWhenReady(boolean play) {
            if (play != playing) {
                // Known at once: what is pressed twice is not undone.
                playing = play;
                state = state.buildUpon().setPlayWhenReady(play, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST).build();
                Native.order(TOGGLE, 0);
            }
            return Futures.immediateVoidFuture();
        }

        @Override
        protected ListenableFuture<?> handlePrepare() {
            return Futures.immediateVoidFuture();
        }

        @Override
        protected ListenableFuture<?> handleStop() {
            return handleSetPlayWhenReady(false);
        }

        @Override
        protected ListenableFuture<?> handleSeek(int item, long position, int command) {
            switch (command) {
                case COMMAND_SEEK_TO_NEXT:
                case COMMAND_SEEK_TO_NEXT_MEDIA_ITEM:
                    Native.order(NEXT, 0);
                    break;
                case COMMAND_SEEK_TO_PREVIOUS:
                case COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM:
                    Native.order(PREVIOUS, 0);
                    break;
                default:
                    Native.order(SEEK, position == C.TIME_UNSET ? 0 : position);
            }
            return Futures.immediateVoidFuture();
        }
    }
}
