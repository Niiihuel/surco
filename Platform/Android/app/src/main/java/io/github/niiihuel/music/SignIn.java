package io.github.niiihuel.music;

import android.annotation.SuppressLint;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.WindowInsets;
import android.webkit.CookieManager;
import android.webkit.WebResourceRequest;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Spotify's own page inside the app, or Deezer's for a television. It closes once it has a login, and the account is not left
 * signed in there. Google and the others refuse to sign in here: it is for the email and the password.
 */
@SuppressLint("ViewConstructor")
final class SignIn extends LinearLayout {
    private static final String DEEZER = "https://www.deezer.com/login?redirect_type=page&redirect_link=%2F%3Ffrom%3Dsign-in";
    private static final String SPOTIFY = "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";

    private final boolean spotify;
    private final Runnable close;
    private final WebView web;
    private final TextView address;
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float density = getResources().getDisplayMetrics().density;
    /** Where the remote points, which begins in the middle. */
    private float x = -1;
    private float y;
    private long pressed;
    private boolean pointing = !hasMouse();
    /** The television moves a cursor of its own with the remote: this one is not for it. */
    private boolean hasCursor;
    private boolean answered;

    @SuppressLint({"SetJavaScriptEnabled", "SetTextI18n"})
    SignIn(MusicActivity activity, boolean spotify, Runnable close) {
        super(activity);
        this.spotify = spotify;
        this.close = close;
        setOrientation(VERTICAL);
        setBackgroundColor(Color.BLACK);
        // The app under it must not feel the fingers.
        setClickable(true);
        setOnApplyWindowInsetsListener((self, insets) -> {
            pad(insets);
            return insets;
        });

        LinearLayout top = new LinearLayout(activity);
        top.setGravity(Gravity.CENTER_VERTICAL);
        Button cancel = new Button(activity, null, android.R.attr.borderlessButtonStyle);
        cancel.setText(android.R.string.cancel);
        cancel.setTextColor(0xFFFF4A5F);
        cancel.setAllCaps(false);
        cancel.setOnClickListener(self -> cancel());
        top.addView(cancel);
        // Whose page asks for the password.
        address = new TextView(activity);
        address.setTextColor(Color.LTGRAY);
        address.setSingleLine(true);
        top.addView(address);
        addView(top);

        Sound.keepAlone(activity);
        web = new WebView(activity);
        web.setBackgroundColor(Color.BLACK);
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setDomStorageEnabled(true);
        web.getSettings().setAllowFileAccess(false);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                // Not into other apps.
                return !"https".equals(request.getUrl().getScheme());
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap icon) {
                address.setText(Uri.parse(url).getHost());
            }

            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean again) {
                look();
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                look();
            }
        });
        addView(web, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        CookieManager.getInstance().removeAllCookies(gone -> web.loadUrl(spotify ? SPOTIFY : DEEZER));
    }

    /** Clear of the bars, the camera and the keyboard. */
    @SuppressWarnings("deprecation")
    private void pad(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            android.graphics.Insets covered = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            setPadding(covered.left, covered.top, covered.right, covered.bottom);
        } else {
            setPadding(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        }
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        super.onSizeChanged(width, height, oldWidth, oldHeight);
        if (x < 0) {
            x = width / 2f;
            y = height / 2f;
        }
    }

    @Override
    protected void dispatchDraw(Canvas canvas) {
        super.dispatchDraw(canvas);
        if (!pointing) return;
        paint.setColor(0x99000000);
        canvas.drawCircle(x, y, 11 * density, paint);
        paint.setColor(pressed != 0 ? 0xFFFF4A5F : Color.WHITE);
        canvas.drawCircle(x, y, 8 * density, paint);
    }

    /** The arrows of a remote move a pointer, and its middle touches there: a page has no order for them. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (hasCursor) return super.dispatchKeyEvent(event);
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        // Faster while it is held.
        float step = down ? (10 + 3 * Math.min(event.getRepeatCount(), 10)) * density : 0;
        switch (event.getKeyCode()) {
            case KeyEvent.KEYCODE_DPAD_LEFT: move(-step, 0); return true;
            case KeyEvent.KEYCODE_DPAD_RIGHT: move(step, 0); return true;
            case KeyEvent.KEYCODE_DPAD_UP: move(0, -step); return true;
            case KeyEvent.KEYCODE_DPAD_DOWN: move(0, step); return true;
            case KeyEvent.KEYCODE_DPAD_CENTER:
                if (event.getRepeatCount() == 0) touch(down);
                return true;
            default: return super.dispatchKeyEvent(event);
        }
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        findCursor(event);
        return super.dispatchGenericMotionEvent(event);
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        findCursor(event);
        return super.dispatchTouchEvent(event);
    }

    private void findCursor(MotionEvent event) {
        if (hasCursor || !event.isFromSource(InputDevice.SOURCE_MOUSE)) return;
        hasCursor = true;
        pointing = false;
        invalidate();
    }

    /** Some televisions list one that nobody has, so an arrow brings the pointer all the same. */
    private static boolean hasMouse() {
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice device = InputDevice.getDevice(id);
            if (device != null && device.supportsSource(InputDevice.SOURCE_MOUSE)) return true;
        }
        return false;
    }

    private void move(float right, float below) {
        pointing = true;
        float to = y + below;
        x = Math.max(0, Math.min(getWidth(), x + right));
        y = Math.max(0, Math.min(getHeight(), to));
        // Past its end, the page goes on.
        if (to != y && web.canScrollVertically(below > 0 ? 1 : -1)) web.scrollBy(0, (int) (to - y));
        invalidate();
    }

    private void touch(boolean down) {
        long now = SystemClock.uptimeMillis();
        if (!down && pressed == 0) return;
        if (down) pressed = now;
        MotionEvent finger = MotionEvent.obtain(pressed, now, down ? MotionEvent.ACTION_DOWN : MotionEvent.ACTION_UP, x, y, 0);
        finger.setSource(InputDevice.SOURCE_TOUCHSCREEN);
        dispatchTouchEvent(finger);
        finger.recycle();
        if (!down) pressed = 0;
        invalidate();
    }

    private void look() {
        String cookies = CookieManager.getInstance().getCookie(spotify ? "https://open.spotify.com/" : "https://www.deezer.com/");
        if (cookies == null) return;
        // The cookie that is the login. The engine takes from the others what it needs.
        String login = spotify ? "sp_dc=" : "arl=";
        for (String cookie : cookies.split("; ")) {
            if (cookie.startsWith(login) && cookie.length() > login.length()) {
                answer(spotify ? cookies : cookie);
                return;
            }
        }
    }

    private void answer(String login) {
        if (answered) return;
        answered = true;
        // The page that plays has the same cookies: the engine opens it again with this login, once these are gone.
        close.run();
        if (login != null) Native.signedIn(Native.utf8(login));
    }

    void back() {
        if (web.canGoBack()) web.goBack();
        else cancel();
    }

    void cancel() {
        answer(null);
    }

    /** Forgets all of it. */
    void end() {
        answered = true;
        web.destroy();
        CookieManager.getInstance().removeAllCookies(null);
        WebStorage.getInstance().deleteAllData();
    }
}
