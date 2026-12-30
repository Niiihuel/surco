package io.github.niiihuel.music;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.ImageDecoder;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.media.AudioManager;
import android.media.MediaRouter2;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.speech.RecognizerIntent;
import android.util.Log;
import android.view.DisplayCutout;
import android.view.Surface;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.FrameLayout;

import io.github.niiihuel.morphglass.MorphglassHostView;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** The window: Morphglass's view, and what the phone shows for the app. */
public final class MusicActivity extends Activity implements MorphglassHostView.HostDelegate {
    private static final String SIGN_IN = "https://www.deezer.com/login?redirect_type=page"
            + "&redirect_link=https%3A%2F%2Fwww.deezer.com%2Fdesktop%2Flogin%2Felectron%2Fcallback";
    private static final int PICTURE = 1;
    private static final int SPEECH = 2;
    private static final int AUDIO_FILES = 3;
    private static final int AUDIO_FOLDER = 4;
    private static final int WIDEVINE = 5;
    /** As large as Deezer shows one. */
    private static final int SIDE = 2048;

    private FrameLayout all;
    private MorphglassHostView view;
    private long handle;
    /** What the window opened with, over the view until that has something to show. */
    private View opening;
    /** The page of a service over all of it, in place of the browser. */
    private SignIn page;
    /** The browser is asked for a login. */
    private boolean signingIn;
    /** Morphglass's: the system's, light words or dark ones. */
    private int barStyle;
    private boolean playerShown;
    private boolean inFront;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        signingIn = saved != null && saved.getBoolean("signingIn");
        Native.start(this);
        Native.activity = this;
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
        behindTheBars();
        all = new FrameLayout(this);
        view = new MorphglassHostView(this, this);
        all.addView(view, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        opening = new View(this);
        opening.setBackgroundResource(R.drawable.opening);
        all.addView(opening, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        all.setOnApplyWindowInsetsListener((v, insets) -> {
            findCamera(insets);
            return v.onApplyWindowInsets(insets);
        });
        setContentView(all);
        handle = Native.open(view, Native.utf8(getCacheDir().getPath()));
        view.setNativeHandle(handle);
        colorBars();
    }

    @Override
    protected void onDestroy() {
        if (page != null) page.cancel();
        view.setNativeHandle(0);
        Native.close(handle);
        handle = 0;
        if (Native.activity == this) Native.activity = null;
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    private void behindTheBars() {
        Window window = getWindow();
        window.setStatusBarColor(Color.TRANSPARENT);
        window.setNavigationBarColor(Color.TRANSPARENT);
        if (Build.VERSION.SDK_INT >= 29) {
            window.setNavigationBarContrastEnforced(false);
            window.setStatusBarContrastEnforced(false);
        }
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams attributes = window.getAttributes();
            attributes.layoutInDisplayCutoutMode = Build.VERSION.SDK_INT >= 30
                    ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                    : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.setAttributes(attributes);
        }
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false);
        else window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    /** An artist's picture goes into it as a drop. */
    private void findCamera(WindowInsets insets) {
        if (getResources().getConfiguration().smallestScreenWidthDp >= 600) return;
        RectF hole = new RectF();
        DisplayCutout cutout = Build.VERSION.SDK_INT >= 28 ? insets.getDisplayCutout() : null;
        if (cutout != null) {
            for (Rect part : cutout.getBoundingRects()) if (part.top <= 0 || part.bottom <= insets.getSystemWindowInsetTop()) hole.set(part);
            // The parts are only about where it is, and often from the edge of the screen.
            Path shape = Build.VERSION.SDK_INT >= 31 ? cutout.getCutoutPath() : null;
            if (shape != null) shape.computeBounds(hole, true);
            else hole.top = Math.max(hole.top, hole.bottom - hole.width());
        }
        float scale = getResources().getDisplayMetrics().density;
        // The views have no size yet the first time.
        float middle = getResources().getDisplayMetrics().widthPixels / 2f;
        if (hole.top <= 0 || Math.abs(hole.centerX() - middle) > 4 * scale) hole.setEmpty();
        Native.camera(hole.left / scale, hole.top / scale, hole.width() / scale, hole.height() / scale);
    }

    @SuppressWarnings("deprecation")
    private void colorBars() {
        int night = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        boolean light = barStyle == 1 || (barStyle == 0 && night == Configuration.UI_MODE_NIGHT_YES);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController controller = getWindow().getInsetsController();
            int dark = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            if (controller != null) controller.setSystemBarsAppearance(light ? 0 : dark, dark);
            return;
        }
        View decor = getWindow().getDecorView();
        int dark = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        decor.setSystemUiVisibility(light ? decor.getSystemUiVisibility() & ~dark : decor.getSystemUiVisibility() | dark);
    }

    @Override
    public void onConfigurationChanged(Configuration changed) {
        super.onConfigurationChanged(changed);
        colorBars();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (handle != 0 && level >= TRIM_MEMORY_RUNNING_LOW) Native.trim(handle);
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        // The music goes on, and coming back finds the app as it was.
        if (page != null) page.back();
        else if (!Native.back(handle)) moveTaskToBack(true);
        draw();
    }

    /**
     * With the player in front and music on, the phone locks with it: its full picture is the lock screen, and
     * closing it leaves the phone's own. Nothing else of the app is over the lock.
     */
    void setPlayerShown(boolean shown) {
        playerShown = shown;
        if (!shown) overLock(false);
        keepOn();
    }

    /** The screen saver of a television does not cover the player while it plays. It asks by itself whether somebody is there. */
    void keepOn() {
        boolean on = playerShown && view.isTelevision() && Sound.of(getApplicationContext()).isPlaying();
        if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    boolean isInFront() {
        return inFront;
    }

    @Override
    protected void onResume() {
        super.onResume();
        inFront = true;
        Installer.ask(this);
    }

    @Override
    protected void onPause() {
        super.onPause();
        inFront = false;
        overLock(playerShown && Sound.of(getApplicationContext()).isPlaying());
    }

    @SuppressWarnings("deprecation")
    private void overLock(boolean over) {
        if (Build.VERSION.SDK_INT >= 27) setShowWhenLocked(over);
        else if (over) getWindow().addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED);
    }

    void draw() {
        view.scheduleFrame();
    }

    /**
     * Deezer's own page on a phone is in its browser, which knows the accounts and the passwords of its owner. Google only signs
     * in there: it refuses a web view. The others sign in a web view of the app, as Deezer does on a television.
     */
    void signIn(String service, String url) {
        boolean television = getPackageManager().hasSystemFeature(PackageManager.FEATURE_LEANBACK);
        if (!"Deezer".equals(service) || television) {
            if (page != null) return;
            page = new SignIn(this, service, url, this::closePage);
            all.addView(page, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
            all.requestApplyInsets();
            page.requestFocus();
            return;
        }
        Intent open = new Intent(Intent.ACTION_VIEW, Uri.parse(SIGN_IN));
        // Any address goes to the browser, and this one could go to Deezer's own app.
        open.setSelector(new Intent(Intent.ACTION_VIEW, Uri.parse("http://")).addCategory(Intent.CATEGORY_BROWSABLE));
        // With this the browser comes over the app, as a tab of it.
        Bundle tab = new Bundle();
        tab.putBinder("android.support.customtabs.extra.SESSION", null);
        try {
            startActivity(open.putExtras(tab));
            signingIn = true;
        } catch (ActivityNotFoundException error) {
            Log.w("Surco", "no browser to sign in", error);
        }
    }

    private void closePage() {
        if (page == null) return;
        all.removeView(page);
        page.end();
        page = null;
        view.requestFocus();
    }

    @Override
    protected void onSaveInstanceState(Bundle saved) {
        super.onSaveInstanceState(saved);
        saved.putBoolean("signingIn", signingIn);
    }

    /** {@code deezer://autolog/<login>}, which any app could open: only if it was asked for. */
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        Uri answer = intent.getData();
        if (!signingIn || answer == null || !"autolog".equals(answer.getHost())) return;
        String login = answer.getLastPathSegment();
        if (login == null) return;
        signingIn = false;
        Native.signedIn(Native.utf8(login));
        draw();
    }

    /** The phone's own list of where it can sound. False where it has none. */
    boolean showRoutes() {
        if (Build.VERSION.SDK_INT >= 34) return MediaRouter2.getInstance(this).showSystemOutputSwitcher();
        // As AndroidX opens it in those before.
        if (Build.VERSION.SDK_INT >= 31) {
            Intent ask = new Intent("com.android.systemui.action.LAUNCH_MEDIA_OUTPUT_DIALOG").setPackage("com.android.systemui")
                    .putExtra("package_name", getPackageName());
            if (getPackageManager().queryBroadcastReceivers(ask, 0).isEmpty()) return false;
            sendBroadcast(ask);
            return true;
        }
        if (Build.VERSION.SDK_INT < 30) return false;
        try {
            startActivity(new Intent("com.android.settings.panel.action.MEDIA_OUTPUT")
                    .putExtra("com.android.settings.panel.extra.PACKAGE_NAME", getPackageName()));
            return true;
        } catch (ActivityNotFoundException error) {
            return false;
        }
    }

    /** The phone's photos, of which the app only gets the one that is chosen. */
    @SuppressWarnings("deprecation")
    void pickAvatar() {
        Intent pick = Build.VERSION.SDK_INT >= 33 ? new Intent(MediaStore.ACTION_PICK_IMAGES)
                : new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
        startActivityForResult(pick.setType("image/*"), PICTURE);
    }

    /** Lets the user choose one or more local audio files to copy into the app's offline library. */
    @SuppressWarnings("deprecation")
    void pickLocalFiles() {
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*")
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                .putExtra(Intent.EXTRA_MIME_TYPES, new String[]{
                        "audio/*", "application/ogg", "video/webm", "application/vnd.apple.mpegurl", "application/x-mpegurl"
                });
        try {
            startActivityForResult(pick, AUDIO_FILES);
        } catch (ActivityNotFoundException error) {
            Log.w("Surco", "no file picker", error);
        }
    }

    /** Lets the user choose a folder whose audio files are copied into the app's offline library. */
    @SuppressWarnings("deprecation")
    void pickLocalFolder() {
        try {
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), AUDIO_FOLDER);
        } catch (ActivityNotFoundException error) {
            Log.w("Surco", "no folder picker", error);
        }
    }

    /** Lets the user choose a Widevine device (.wvd) file for offline downloads. */
    @SuppressWarnings("deprecation")
    void pickWidevineDevice() {
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
        try {
            startActivityForResult(pick, WIDEVINE);
        } catch (ActivityNotFoundException error) {
            Log.w("Surco", "no file picker", error);
            Native.pickedWidevine(Native.utf8(""));
        }
    }

    /** The system's own way to hear somebody, which has the microphone of the remote. */
    @SuppressWarnings("deprecation")
    void listen() {
        try {
            startActivityForResult(new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_WEB_SEARCH), SPEECH);
        } catch (ActivityNotFoundException error) {
            // shortcut: a television without Google's apps shows the button all the same; when somebody has one, ask first.
            Log.w("Surco", "nothing hears here", error);
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int request, int result, Intent chosen) {
        super.onActivityResult(request, result, chosen);
        if (request == SPEECH && result == RESULT_OK && chosen != null) {
            List<String> heard = chosen.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
            if (heard != null && !heard.isEmpty()) Native.heard(Native.utf8(heard.get(0)));
            draw();
        }
        if (request == AUDIO_FILES && result == RESULT_OK && chosen != null) {
            List<Uri> uris = new ArrayList<>();
            ClipData clip = chosen.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    Uri item = clip.getItemAt(i).getUri();
                    if (item != null) uris.add(item);
                }
            } else if (chosen.getData() != null) {
                uris.add(chosen.getData());
            }
            if (!uris.isEmpty()) {
                new Thread(() -> copyLocalFiles(uris)).start();
            }
            return;
        }
        if (request == AUDIO_FOLDER && result == RESULT_OK && chosen != null && chosen.getData() != null) {
            Uri tree = chosen.getData();
            new Thread(() -> copyLocalTree(tree)).start();
            return;
        }
        if (request == WIDEVINE) {
            if (result != RESULT_OK || chosen == null || chosen.getData() == null) {
                Native.pickedWidevine(Native.utf8(""));
                return;
            }
            final Uri source = chosen.getData();
            new Thread(() -> {
                File file = new File(getCacheDir(), "picked-device.wvd");
                boolean copied = false;
                try (InputStream in = getContentResolver().openInputStream(source);
                     OutputStream out = new FileOutputStream(file)) {
                    if (in == null) throw new IOException("no stream");
                    byte[] buffer = new byte[8192];
                    int read;
                    while ((read = in.read(buffer)) != -1) out.write(buffer, 0, read);
                    copied = true;
                } catch (IOException | RuntimeException error) {
                    Log.w("Surco", "no widevine device", error);
                }
                final String path = copied ? file.getPath() : "";
                Native.MAIN.post(() -> {
                    Native.pickedWidevine(Native.utf8(path));
                    draw();
                });
            }).start();
            return;
        }
        if (request != PICTURE || result != RESULT_OK || chosen == null || chosen.getData() == null) return;
        new Thread(() -> {
            File file = new File(getCacheDir(), "avatar.jpg");
            file.delete();
            try (OutputStream out = new FileOutputStream(file)) {
                // All of it, and a JPEG whatever it was. Where it was taken stays here.
                read(chosen.getData()).compress(Bitmap.CompressFormat.JPEG, 90, out);
            } catch (IOException | RuntimeException error) {
                Log.w("Surco", "no picture", error);
            }
            Native.MAIN.post(() -> {
                Native.picked(Native.utf8(file.getPath()));
                draw();
            });
        }).start();
    }

    private Bitmap read(Uri picture) throws IOException {
        if (Build.VERSION.SDK_INT >= 28) {
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(getContentResolver(), picture), (decoder, info, source) -> {
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                int side = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                decoder.setTargetSampleSize(Math.max(1, side / SIDE));
            });
        }
        // shortcut: these do not turn a photo that was taken sideways, read its EXIF if somebody with Android 8 complains.
        try (InputStream in = getContentResolver().openInputStream(picture)) {
            return BitmapFactory.decodeStream(in);
        }
    }

    private File managedLocalDir() {
        File dir = new File(getFilesDir(), "music/local");
        dir.mkdirs();
        return dir;
    }

    private static String safeName(String name, String fallback) {
        if (name == null || name.trim().isEmpty()) return fallback;
        String clean = name.replace('/', '_').replace('\\', '_').replace('\0', '_').trim();
        if (clean.equals(".") || clean.equals("..")) return fallback;
        return clean;
    }

    private String displayName(Uri uri) {
        try (Cursor cursor = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                return cursor.getString(0);
            }
        } catch (RuntimeException ignored) {}
        String segment = uri.getLastPathSegment();
        if (segment != null) {
            int slash = Math.max(segment.lastIndexOf('/'), segment.lastIndexOf(':'));
            if (slash >= 0 && slash + 1 < segment.length()) return segment.substring(slash + 1);
        }
        return "audio";
    }

    private static boolean isSupportedLocalAsset(String name) {
        String lower = name.toLowerCase(Locale.ROOT);
        int dot = lower.lastIndexOf('.');
        if (dot < 0 || dot + 1 >= lower.length()) return false;
        String ext = lower.substring(dot + 1);
        switch (ext) {
            case "flac": case "mp3": case "m4a": case "mp4": case "aac":
            case "ogg": case "oga": case "opus": case "wav": case "aif": case "aiff":
            case "webm": case "mka": case "caf": case "lrc":
            case "m3u": case "m3u8":
            case "jpg": case "jpeg": case "png": case "webp":
                return true;
            default:
                return false;
        }
    }

    private File copyUriToDir(Uri uri, File dir, String preferredName) {
        String name = safeName(preferredName, "track");
        File target = new File(dir, name);
        if (target.exists()) {
            int dot = name.lastIndexOf('.');
            String stem = dot > 0 ? name.substring(0, dot) : name;
            String ext = dot > 0 ? name.substring(dot) : "";
            for (int n = 2; target.exists() && n < 10_000; n++) {
                target = new File(dir, stem + " (" + n + ")" + ext);
            }
        }
        File tmp = new File(dir, target.getName() + ".part");
        try (InputStream in = getContentResolver().openInputStream(uri);
             OutputStream out = new FileOutputStream(tmp)) {
            if (in == null) return null;
            byte[] buf = new byte[65536];
            int read;
            while ((read = in.read(buf)) > 0) out.write(buf, 0, read);
        } catch (IOException | RuntimeException error) {
            tmp.delete();
            Log.w("Surco", "could not copy local audio", error);
            return null;
        }
        if (tmp.renameTo(target)) return target;
        tmp.delete();
        return null;
    }

    private void copyLocalFiles(List<Uri> uris) {
        File dir = managedLocalDir();
        StringBuilder joined = new StringBuilder();
        for (Uri uri : uris) {
            File copied = copyUriToDir(uri, dir, displayName(uri));
            if (copied != null) {
                if (joined.length() > 0) joined.append('\n');
                joined.append(copied.getPath());
            }
        }
        if (joined.length() > 0) {
            String payload = joined.toString();
            Native.MAIN.post(() -> {
                Native.importedLocal(Native.utf8(payload));
                draw();
            });
        }
    }

    private void copyLocalTree(Uri treeUri) {
        String rootDoc = DocumentsContract.getTreeDocumentId(treeUri);
        File rootDir = new File(managedLocalDir(), safeName(rootDoc, "imported-" + System.currentTimeMillis()));
        rootDir.mkdirs();
        copyTreeRecursive(treeUri, rootDoc, rootDir, 0);
        String path = rootDir.getPath();
        Native.MAIN.post(() -> {
            Native.importedLocal(Native.utf8(path));
            draw();
        });
    }

    private void copyTreeRecursive(Uri treeUri, String docId, File destDir, int depth) {
        if (depth > 10) return;
        Uri childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, docId);
        String[] cols = new String[]{
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE
        };
        try (Cursor cursor = getContentResolver().query(childrenUri, cols, null, null, null)) {
            if (cursor == null) return;
            while (cursor.moveToNext()) {
                String childId = cursor.getString(0);
                String name = cursor.getString(1);
                String mime = cursor.getString(2);
                if (name == null || name.startsWith(".")) continue;
                if (DocumentsContract.Document.MIME_TYPE_DIR.equals(mime)) {
                    File sub = new File(destDir, safeName(name, "folder"));
                    sub.mkdirs();
                    copyTreeRecursive(treeUri, childId, sub, depth + 1);
                } else if (isSupportedLocalAsset(name)) {
                    Uri docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childId);
                    copyUriToDir(docUri, destDir, name);
                }
            }
        } catch (RuntimeException error) {
            Log.w("Surco", "could not read local folder", error);
        }
    }

    // What the view hears goes to C++ as it is.

    @Override
    public void onAttachSurface(long handle, Surface surface, int width, int height) {
        Native.attach(handle, surface, width, height);
    }

    @Override
    public void onResizeSurface(long handle, int width, int height) {
        Native.resize(handle, width, height);
    }

    @Override
    public void onDetachSurface(long handle) {
        Native.detach(handle);
    }

    @Override
    public double onTick(long handle, double time) {
        double next = Native.tick(handle, time);
        if (opening != null) {
            View gone = opening;
            opening = null;
            // The frame is drawn, but not on the screen yet. A keyboard that goes would leave the bars to be seen.
            gone.animate().alpha(0).setStartDelay(100).setDuration(250).withEndAction(() -> {
                all.removeView(gone);
                getWindow().setBackgroundDrawableResource(R.color.icon_ground);
            });
        }
        return next;
    }

    @Override
    public void onUpdateEnvironment(long handle, double scale, boolean dark, boolean rightToLeft, double top, double left,
            double bottom, double right, double cornerRadius) {
        Native.environment(handle, scale, dark, rightToLeft, top, left, bottom, right, cornerRadius);
    }

    @Override
    public void onPointerEvent(long handle, int phase, int pointer, int kind, double x, double y, double pressure,
            int buttons, int modifiers, double time) {
        Native.pointer(handle, phase, pointer, kind, x, y, pressure, buttons, modifiers, time);
    }

    @Override
    public void onHoverEvent(long handle, double x, double y, boolean exited, int modifiers, double time) {
        Native.hover(handle, x, y, exited, modifiers, time);
    }

    @Override
    public void onScrollWheelEvent(long handle, double x, double y, double deltaX, double deltaY, int modifiers, double time) {
        Native.scroll(handle, x, y, deltaX, deltaY, modifiers, time);
    }

    @Override
    public void onKeyEvent(long handle, int key, boolean pressed, boolean repeats, int modifiers, String characters) {
        Native.key(handle, key, pressed, repeats, modifiers, Native.utf8(characters));
    }

    @Override
    public void onInsertText(long handle, String text) {
        Native.insert(handle, Native.utf8(text));
    }

    @Override
    public void onSetMarkedText(long handle, String text, int caret) {
        Native.mark(handle, Native.utf8(text), caret);
    }

    @Override
    public void onUnmarkText(long handle) {
        Native.unmark(handle);
    }

    @Override
    public void onStatusBarStyleChanged(int style) {
        barStyle = style;
        runOnUiThread(this::colorBars);
    }

    @Override
    public void onHomeIndicatorAutoHiddenChanged(boolean hidden) {}
}
