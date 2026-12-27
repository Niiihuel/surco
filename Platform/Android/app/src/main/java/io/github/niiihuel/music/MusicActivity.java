package io.github.niiihuel.music;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.media.AudioManager;
import android.os.Build;
import android.os.Bundle;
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

/** The window: Morphglass's view, and Spotify's page over it while the listener signs in. */
public final class MusicActivity extends Activity implements MorphglassHostView.HostDelegate {
    private FrameLayout all;
    private MorphglassHostView view;
    private long handle;
    private SignIn page;
    /** Morphglass's: the system's, light words or dark ones. */
    private int barStyle;
    private boolean playerShown;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        Native.start(this);
        Native.activity = this;
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
        behindTheBars();
        all = new FrameLayout(this);
        view = new MorphglassHostView(this, this);
        all.addView(view, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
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
        if (page != null) page.back();
        // The music goes on, and coming back finds the app as it was.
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
    }

    @Override
    protected void onPause() {
        super.onPause();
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

    void signIn() {
        if (page != null) return;
        page = new SignIn(this, this::closePage);
        all.addView(page, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        all.requestApplyInsets();
    }

    private void closePage() {
        if (page == null) return;
        all.removeView(page);
        page.end();
        page = null;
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
        return Native.tick(handle, time);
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
