package io.github.niiihuel.music;

import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import android.view.Surface;

import io.github.niiihuel.morphglass.MorphglassHostView;

import java.nio.charset.StandardCharsets;
import java.util.Locale;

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
        byte[] failure = start(app, utf8(app.getFilesDir().getPath() + "/music"), utf8(Locale.getDefault().toLanguageTag()));
        if (failure.length > 0) throw new IllegalStateException(text(failure));
    }

    static byte[] utf8(String text) {
        return text == null ? new byte[0] : text.getBytes(StandardCharsets.UTF_8);
    }

    private static String text(byte[] utf8) {
        return new String(utf8, StandardCharsets.UTF_8);
    }

    // All of these are for the UI thread, but for `said`.

    private static native byte[] start(Context context, byte[] files, byte[] language);

    /** What `run` was given. */
    private static native void perform(long work);

    /** What the script says in the page with this number, or null when that is gone. */
    static native void said(long page, byte[] text);

    /** One of the actions of {@link Sound}. */
    static native void order(int action, double number);

    static native void signedIn(byte[] login);

    /** The file of the picture that was chosen for the account. */
    static native void picked(byte[] file);

    /** Newline-separated paths of audio files or folders copied for offline playback. */
    static native void importedLocal(byte[] paths);

    static native void pickedWidevine(byte[] file);

    /** What somebody said, after {@code listen}. */
    static native void heard(byte[] text);

    /** Why the phone did not take the later version, or nothing if somebody said no. */
    static native void notInstalled(byte[] reason);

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

    private static void page(long number, byte[] address, byte[] script, byte[] login) {
        MAIN.post(() -> Sound.of(app).open(number, text(address), text(script), text(login)));
    }

    private static void script(long none, byte[] code) {
        MAIN.post(() -> Sound.of(app).run(text(code)));
    }

    /** On the UI thread, as what C++ observes. */
    private static void state(byte[] address, byte[] title, byte[] artist, byte[] album, byte[] cover, long position,
            long duration, boolean playing, boolean buffering) {
        Sound.of(app).show(text(address), text(title), text(artist), text(album), text(cover), position, duration, playing, buffering);
    }

    private static void playerShown(boolean shown) {
        if (activity != null) activity.setPlayerShown(shown);
    }

    private static void install(byte[] file) {
        Installer.install(app, text(file));
    }

    private static void signIn(String service, String url) {
        MAIN.post(() -> {
            if (activity != null) activity.signIn(service, url);
        });
    }

    private static void pickAvatar() {
        if (activity != null) activity.pickAvatar();
    }

    private static void pickLocalFiles() {
        if (activity != null) activity.pickLocalFiles();
    }

    private static void pickLocalFolder() {
        if (activity != null) activity.pickLocalFolder();
    }

    private static void pickWidevineDevice() {
        if (activity != null) activity.pickWidevineDevice();
        else pickedWidevine(utf8(""));
    }

    private static void listen() {
        if (activity != null) activity.listen();
    }

    private static boolean routes() {
        return activity != null && activity.showRoutes();
    }

    private static void share(byte[] title, byte[] url) {
        // The title is over the link in the system's sheet, and what a mail is about.
        final Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text(url))
                .putExtra(Intent.EXTRA_TITLE, text(title)).putExtra(Intent.EXTRA_SUBJECT, text(title));
        MAIN.post(() -> {
            if (activity != null) activity.startActivity(Intent.createChooser(send, null));
        });
    }
}
