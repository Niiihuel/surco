package io.github.niiihuel.surco;

import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import androidx.core.content.ContextCompat;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;

import com.google.common.util.concurrent.ListenableFuture;

import org.json.JSONObject;

/** Bridge between the Rust engine (JNI, any thread) and the Media3 session. All state is main-thread only. */
public final class SurcoMedia {

    private static final String TAG = "SurcoMedia";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static SurcoPlayer player;
    private static Context app;
    private static ListenableFuture<MediaController> controller;
    private static AudioManager audio;
    private static AudioFocusRequest focus;
    private static boolean focused;
    // Set when a transient focus loss paused us; any user command clears it so we never resume unasked.
    private static boolean resumeOnGain;
    private static boolean noisyRegistered;
    private static BroadcastReceiver noisy;

    private SurcoMedia() {}

    public static void start(Context context) {
        MAIN.post(() -> {
            try {
                app = context.getApplicationContext();
                player();
                audio = app.getSystemService(AudioManager.class);
                if (controller == null) {
                    // Holding a controller is what makes the system start and bind the service.
                    SessionToken token = new SessionToken(app, new ComponentName(app, SurcoPlaybackService.class));
                    controller = new MediaController.Builder(app, token).buildAsync();
                }
            } catch (Exception e) {
                Log.e(TAG, "start failed", e);
            }
        });
    }

    public static void stop() {
        MAIN.post(() -> {
            try {
                player().apply(new JSONObject("{\"track\":null,\"duration\":0,\"elapsed\":0,\"rate\":0}"));
                updateAudioRouting(false);
                // Focus outlives a pause, so a transient loss can still hand it back; only stopping gives it up.
                if (focused) {
                    audio.abandonAudioFocusRequest(focus);
                    focused = false;
                }
                resumeOnGain = false;
                if (controller != null) {
                    MediaController.releaseFuture(controller);
                    controller = null;
                }
            } catch (Exception e) {
                Log.e(TAG, "stop failed", e);
            }
        });
    }

    public static void publish(String json) {
        MAIN.post(() -> {
            try {
                player().apply(new JSONObject(json));
                updateAudioRouting(player().isPlayingNow());
            } catch (Exception e) {
                Log.e(TAG, "publish failed", e);
            }
        });
    }

    public static void artwork(String trackId, String url, byte[] bytes) {
        MAIN.post(() -> {
            try {
                player().artwork(trackId, url, bytes);
            } catch (Exception e) {
                Log.e(TAG, "artwork failed", e);
            }
        });
    }

    static SurcoPlayer player() {
        if (player == null) player = new SurcoPlayer();
        return player;
    }

    static void send(int kind, double value) {
        try {
            nativeEvent(kind, value);
        } catch (UnsatisfiedLinkError e) {
            Log.e(TAG, "nativeEvent unavailable", e);
        }
    }

    static void userCommand() {
        resumeOnGain = false;
    }

    private static void updateAudioRouting(boolean playing) {
        if (app == null) return;
        if (playing && !focused) {
            if (focus == null) {
                focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                        .setAudioAttributes(new AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build())
                        .setOnAudioFocusChangeListener(SurcoMedia::onFocusChange, MAIN)
                        .build();
            }
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
        if (playing && !noisyRegistered) {
            if (noisy == null) {
                noisy = new BroadcastReceiver() {
                    @Override
                    public void onReceive(Context context, Intent intent) {
                        send(2, 0);
                    }
                };
            }
            ContextCompat.registerReceiver(app, noisy,
                    new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                    ContextCompat.RECEIVER_NOT_EXPORTED);
            noisyRegistered = true;
        } else if (!playing && noisyRegistered) {
            app.unregisterReceiver(noisy);
            noisyRegistered = false;
        }
    }

    private static void onFocusChange(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_LOSS:
                focused = false;
                resumeOnGain = false;
                send(2, 0);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                if (player().isPlayingNow()) {
                    resumeOnGain = true;
                    send(2, 0);
                }
                break;
            case AudioManager.AUDIOFOCUS_GAIN:
                if (resumeOnGain) {
                    resumeOnGain = false;
                    send(1, 0);
                }
                break;
            default:
                // Ducking is automatic on API 26+.
                break;
        }
    }

    private static native void nativeEvent(int kind, double value);
}
