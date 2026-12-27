package io.github.niiihuel.music;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.view.Surface;

import io.github.niiihuel.morphglass.MorphglassHostView;

import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.TimeZone;

/** The app in C++ ({@code MusicAndroid.cpp}), and what it asks of the phone. Texts go between them in UTF-8. */
final class Native {
    static {
        System.loadLibrary("MusicAndroid");
    }

    static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** The one on the screen, or none. Only for the UI thread. */
    static MusicActivity activity;
    private static Context app;

    private Native() {}

    /** Once in the life of the process, whichever comes first: the activity, or the service by itself. */
    static void start(Context context) {
        if (app != null) return;
        app = context.getApplicationContext();
        // In a folder of its own: Surco 1 had its library in a file of the same name.
        byte[] failure = start(utf8(app.getFilesDir().getPath() + "/music"), utf8(Build.MODEL), utf8(TimeZone.getDefault().getID()),
            utf8(Locale.getDefault().toLanguageTag()));
        if (failure.length > 0) throw new IllegalStateException(text(failure));
    }

    static byte[] utf8(String text) {
        return text == null ? new byte[0] : text.getBytes(StandardCharsets.UTF_8);
    }

    private static String text(byte[] utf8) {
        return new String(utf8, StandardCharsets.UTF_8);
    }

    // All of these are for the UI thread, but for `heard`.

    private static native byte[] start(byte[] files, byte[] name, byte[] zone, byte[] language);

    /** What `run` was given. */
    private static native void perform(long work);

    static native void heard(long song, int what, long number, byte[] text);

    static native void signedIn(byte[] cookies);

    static native long open(MorphglassHostView view, byte[] cache);

    static native void close(long handle);

    static native void attach(long handle, Surface surface, int width, int height);

    static native void resize(long handle, int width, int height);

    static native void detach(long handle);

    static native void trim(long handle);

    static native double tick(long handle, double time);

    static native void environment(long handle, double scale, boolean dark, boolean rightToLeft, double top, double left,
            double bottom, double right, double cornerRadius);

    /** Where a phone has its camera, in points of the window. As large as 0 if not in the middle of its top. */
    static native void camera(double x, double y, double width, double height);

    static native void pointer(long handle, int phase, int pointer, int kind, double x, double y, double pressure,
            int buttons, int modifiers, double time);

    static native void hover(long handle, double x, double y, boolean exited, int modifiers, double time);

    static native void scroll(long handle, double x, double y, double deltaX, double deltaY, int modifiers, double time);

    static native void key(long handle, int key, boolean pressed, boolean repeats, int modifiers, byte[] characters);

    static native void insert(long handle, byte[] text);

    static native void mark(long handle, byte[] text, int caret);

    static native void unmark(long handle);

    static native boolean back(long handle);

    // Called from C++, on any thread.

    private static void run(long work) {
        MAIN.post(() -> {
            perform(work);
            // What it changed is only drawn if a frame is asked for.
            if (activity != null) activity.draw();
        });
    }

    private static void load(long id, boolean next, byte[][] texts, long position, boolean play) {
        MAIN.post(() -> Sound.of(app).load(id, next, text(texts[0]), text(texts[1]), text(texts[2]), text(texts[3]),
                text(texts[4]), text(texts[5]), text(texts[6]), position, play));
    }

    private static void order(int what, long number) {
        MAIN.post(() -> Sound.of(app).order(what, number));
    }

    private static void playerShown(boolean shown) {
        if (activity != null) activity.setPlayerShown(shown);
    }

    private static void signIn() {
        MAIN.post(() -> {
            if (activity != null) activity.signIn();
        });
    }

    private static void share(byte[] text) {
        final Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text(text));
        MAIN.post(() -> {
            if (activity != null) activity.startActivity(Intent.createChooser(send, null));
        });
    }

    private static void copy(byte[] text) {
        app.getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText(null, text(text)));
    }

    /** Android gives it only while the app is in front. */
    private static byte[] paste() {
        final ClipData clip = app.getSystemService(ClipboardManager.class).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return bytes(null);
        return bytes(clip.getItemAt(0).coerceToText(app).toString());
    }
}
