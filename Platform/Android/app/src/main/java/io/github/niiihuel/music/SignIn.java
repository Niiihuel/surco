package io.github.niiihuel.music;

import android.annotation.SuppressLint;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.view.Gravity;
import android.view.WindowInsets;
import android.webkit.CookieManager;
import android.webkit.WebResourceRequest;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Deezer's own page, which closes once it has a login. The account is not left signed in there. */
@SuppressLint("ViewConstructor")
final class SignIn extends LinearLayout {
    private static final String PAGE = "https://www.deezer.com/login?redirect_type=page&redirect_link=%2F%3Ffrom%3Dsign-in";
    /** The cookie that is the login. */
    private static final String LOGIN = "arl=";

    private final Runnable close;
    private final WebView web;
    private final TextView address;
    private boolean answered;

    @SuppressLint({"SetJavaScriptEnabled", "SetTextI18n"})
    SignIn(MusicActivity activity, Runnable close) {
        super(activity);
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
        CookieManager.getInstance().removeAllCookies(gone -> web.loadUrl(PAGE));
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

    private void look() {
        String cookies = CookieManager.getInstance().getCookie("https://www.deezer.com/");
        if (cookies == null) return;
        for (String cookie : cookies.split("; ")) {
            if (cookie.startsWith(LOGIN) && cookie.length() > LOGIN.length()) {
                answer(cookie.substring(LOGIN.length()));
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
