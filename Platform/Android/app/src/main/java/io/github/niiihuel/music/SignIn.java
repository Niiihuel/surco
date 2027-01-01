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
import android.webkit.WebResourceResponse;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.util.Map;

/**
 * The service's own page inside the app. It closes once it has a login, and the account is not left signed in there. Google and
 * the others refuse to sign in here: it is for the email and the password.
 */
@SuppressLint("ViewConstructor")
final class SignIn extends LinearLayout {
    /** Refused with anything after it. */
    private static final String DEEZER = "https://account.deezer.com/en/login/";
    private static final String SPOTIFY = "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
    private static final String APPLE_MUSIC = "https://music.apple.com/browse";
    private static final String QOBUZ = "https://play.qobuz.com/login";
    private static final String TIDAL = "https://tidal.com/login";
    private static final String TIDAL_REDIRECT = "https://tidal.com/android/login/auth";

    private static final String QOBUZ_HOOK =
            "(function(){"
            + "if(window.__surcoQobuzHooked)return;window.__surcoQobuzHooked=true;"
            + "window.__surcoQobuzAppId=window.__surcoQobuzAppId||'';"
            + "function isApi(u){return u&&u.indexOf('/api.json/')!==-1;}"
            + "function isLogin(u){return isApi(u)&&u.indexOf('/user/login')!==-1;}"
            + "function headerApp(h){if(!h)return '';try{if(typeof h.get==='function')return h.get('X-App-Id')||'';"
            + "for(var k in h){if(k.toLowerCase()==='x-app-id')return String(h[k]);}}catch(e){}return '';}"
            + "function noteApp(u,a){if(isApi(u)&&a)window.__surcoQobuzAppId=a;}"
            + "function report(uid,token){if(!uid||!token||window.__surcoQobuzSent)return;var n=0;"
            + "function go(){if(window.__surcoQobuzSent)return;var a=window.__surcoQobuzAppId||'';n++;"
            + "if(!a&&n<20){setTimeout(go,200);return;}window.__surcoQobuzSent=true;"
            + "new Image().src='surco-qobuz://login?u='+encodeURIComponent(String(uid))+'&t='+encodeURIComponent(String(token))+'&a='+encodeURIComponent(String(a));}go();}"
            + "function handle(d){if(!d||typeof d!=='object')return;"
            + "var uid=(d.user&&(d.user.id||d.user.user_id))||d.user_id;"
            + "var t=d.user_auth_token||(d.user&&d.user.user_auth_token);if(uid&&t)report(uid,t);}"
            + "if(window.fetch){var of=window.fetch;window.fetch=function(input,init){"
            + "var u=typeof input==='string'?input:(input&&input.url)||'';"
            + "noteApp(u,headerApp((init&&init.headers)||(input&&input.headers)));"
            + "return of.apply(this,arguments).then(function(r){if(isLogin(u)&&r){try{r.clone().text().then(function(s){try{handle(JSON.parse(s));}catch(e){}},function(){});}catch(e){}}return r;});};}"
            + "var oo=XMLHttpRequest.prototype.open,os=XMLHttpRequest.prototype.setRequestHeader,od=XMLHttpRequest.prototype.send;"
            + "XMLHttpRequest.prototype.open=function(m,u){this.__surcoUrl=String(u||'');this.__surcoAppId='';return oo.apply(this,arguments);};"
            + "XMLHttpRequest.prototype.setRequestHeader=function(n,v){if(String(n).toLowerCase()==='x-app-id'&&v){this.__surcoAppId=String(v);noteApp(this.__surcoUrl,this.__surcoAppId);}return os.apply(this,arguments);};"
            + "XMLHttpRequest.prototype.send=function(){var s=this;noteApp(s.__surcoUrl,s.__surcoAppId);"
            + "if(isLogin(s.__surcoUrl)){s.addEventListener('load',function(){try{handle(JSON.parse(s.responseText));}catch(e){}});}return od.apply(this,arguments);};"
            + "})();";

    private final String service;
    private final Runnable close;
    private final WebView web;
    private final TextView address;
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float density = getResources().getDisplayMetrics().density;
    private volatile String capturedAppId;
    /** Where the remote points, which begins in the middle. */
    private float x = -1;
    private float y;
    private long pressed;
    private boolean pointing = !hasMouse();
    /** The television moves a cursor of its own with the remote: this one is not for it. */
    private boolean hasCursor;
    private boolean answered;

    @SuppressLint({"SetJavaScriptEnabled", "SetTextI18n"})
    SignIn(MusicActivity activity, String service, String url, Runnable close) {
        super(activity);
        this.service = service;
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
                String url = request.getUrl().toString();
                if ("Tidal".equals(service) && url.startsWith(TIDAL_REDIRECT)) {
                    if (Uri.parse(url).getQueryParameter("code") != null) answer(url);
                    return true;
                }
                if (url.startsWith("surco-qobuz://")) {
                    if ("Qobuz".equals(service)) handleQobuz(Uri.parse(url));
                    return true;
                }
                // Not into other apps.
                return !"https".equals(request.getUrl().getScheme());
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if ("surco-qobuz".equals(uri.getScheme())) {
                    if ("Qobuz".equals(service)) handleQobuz(uri);
                    return new WebResourceResponse("text/plain", "UTF-8", new ByteArrayInputStream(new byte[0]));
                }
                String host = uri.getHost();
                if ("Qobuz".equals(service) && host != null && (host.equals("qobuz.com") || host.endsWith(".qobuz.com"))) {
                    Map<String, String> headers = request.getRequestHeaders();
                    if (headers != null) {
                        for (Map.Entry<String, String> entry : headers.entrySet()) {
                            if (entry.getKey() != null && "x-app-id".equalsIgnoreCase(entry.getKey())
                                    && entry.getValue() != null && !entry.getValue().isEmpty()) {
                                capturedAppId = entry.getValue();
                            }
                        }
                    }
                }
                return super.shouldInterceptRequest(view, request);
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap icon) {
                address.setText(Uri.parse(url).getHost());
                if ("Qobuz".equals(service)) view.evaluateJavascript(QOBUZ_HOOK, null);
                tidal(url);
            }

            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean again) {
                tidal(url);
                look();
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                if ("Qobuz".equals(service)) view.evaluateJavascript(QOBUZ_HOOK, null);
                look();
            }
        });
        addView(web, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        CookieManager.getInstance().removeAllCookies(gone -> {
            web.loadUrl(url != null && !url.isEmpty() ? url : defaultUrl(service));
            watch();
        });
    }

    /** Android does not tell of a new cookie, and a page can save its login without going to another: Apple Music's does. */
    private void watch() {
        if (answered) return;
        look();
        postDelayed(this::watch, 500);
    }

    private static String defaultUrl(String service) {
        switch (service) {
            case "Spotify": return SPOTIFY;
            case "Apple Music": return APPLE_MUSIC;
            case "Tidal": return TIDAL;
            case "Qobuz": return QOBUZ;
            default: return DEEZER;
        }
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
        if ("Apple Music".equals(service)) {
            String cookies = CookieManager.getInstance().getCookie("https://music.apple.com/");
            if (cookies == null || !cookies.contains("media-user-token=")) {
                String other = CookieManager.getInstance().getCookie("https://www.apple.com/");
                if (other != null && other.contains("media-user-token=")) cookies = other;
            }
            if (cookies == null) return;
            String prefix = "media-user-token=";
            for (String cookie : cookies.split("; ")) {
                if (cookie.startsWith(prefix) && cookie.length() > prefix.length()) {
                    answer(cookie);
                    return;
                }
            }
            return;
        }
        if (!"Spotify".equals(service) && !"Deezer".equals(service)) return;
        boolean spotify = "Spotify".equals(service);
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

    private void tidal(String url) {
        if ("Tidal".equals(service) && url != null && url.startsWith(TIDAL_REDIRECT)
                && Uri.parse(url).getQueryParameter("code") != null) {
            answer(url);
        }
    }

    private void handleQobuz(Uri uri) {
        if (answered) return;
        String u = uri.getQueryParameter("u");
        String t = uri.getQueryParameter("t");
        String a = uri.getQueryParameter("a");
        if (a == null || a.isEmpty()) a = capturedAppId;
        if (u == null || u.isEmpty() || t == null || t.isEmpty() || a == null || a.isEmpty()) return;
        try {
            String json = new JSONObject().put("user_id", u).put("user_auth_token", t).put("app_id", a).toString();
            // This callback can come from the loader's thread.
            web.post(() -> answer(json));
        } catch (JSONException ignored) {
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
