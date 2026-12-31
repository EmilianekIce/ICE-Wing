package net.icewing.preview;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.res.AssetManager;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Message;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Toast;
import android.window.OnBackInvokedDispatcher;

import org.json.JSONObject;

import java.io.IOException;
import java.io.InputStream;
import java.util.HashMap;
import java.util.Map;

/** The installed game has a persistent web origin and exposes no Java objects to JS. */
public final class GameActivity extends Activity {
    private static final String HOST = "appassets.androidplatform.net";
    private static final String PLAY = "https://" + HOST + "/play/";
    private FrameLayout screen, stack;
    private WebView game;
    private GameKeyboard keyboard;
    private WebView editing;
    private GameUpdates updates;
    private boolean resumed;

    @Override @SuppressWarnings("deprecation")
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().setDecorFitsSystemWindows(false);
        screen = new FrameLayout(this);
        screen.setBackgroundColor(0xff070e19);
        stack = new FrameLayout(this);
        screen.addView(stack);
        screen.setOnApplyWindowInsetsListener((view, insets) -> {
            Insets gap = insets.getInsets(WindowInsets.Type.displayCutout()
                    | WindowInsets.Type.systemBars());
            view.setPadding(gap.left, gap.top, gap.right, gap.bottom);
            // Even when the player explicitly switches to the system IME, fit
            // only the native editor above it. Keep the table's viewport stable.
            if (keyboard != null) {
                int ime = insets.getInsets(WindowInsets.Type.ime()).bottom;
                keyboard.setPadding(0, 0, 0, Math.max(0, ime - gap.bottom));
            }
            return WindowInsets.CONSUMED;
        });
        setContentView(screen);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        // Never take a URL, player data or commands from a launch intent.
        if (Update.PACKAGE.equals(getPackageName())) updates = new GameUpdates(this);
        game = newWindow();
        game.loadUrl(PLAY);
        if (saved == null) {
            new AlertDialog.Builder(this)
                    .setTitle("Play the latest ICE-Wing at icewing.net")
                    .setMessage("We've moved to the browser. It's our best-optimized version, and releasing every fix separately for Windows, Linux and Android takes too much time right now. We may resume separate releases later. We also plan an offline app built on the web version.\n\nYou can still play against a bot here. Public and private games require the web version. Your saves stay in this app.")
                    .setNegativeButton("Continue offline", null)
                    .setPositiveButton("Play in browser", (dialog, which) -> {
                        try {
                            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse("https://icewing.net/play/")));
                        } catch (ActivityNotFoundException ignored) {
                            android.widget.Toast.makeText(this, "Open icewing.net in a browser", android.widget.Toast.LENGTH_LONG).show();
                        }
                    }).show();
        }
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            WindowInsetsController controls = getWindow().getInsetsController();
            if (controls != null) {
                controls.setSystemBarsBehavior(
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                controls.hide(WindowInsets.Type.systemBars());
            }
        }
    }

    private WebView newWindow() {
        WebView view = new WebView(this);
        view.setBackgroundColor(0xff070e19);
        WebSettings settings = view.getSettings();
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setUserAgentString(settings.getUserAgentString() + " ICEWingAndroid/1");
        settings.setUseWideViewPort(true);
        settings.setSupportZoom(false);
        // The game handles taps on its next rendered frame. It needs a real
        // opener and a private MessageChannel for History and Tutorial.
        settings.setSupportMultipleWindows(true);
        settings.setJavaScriptCanOpenWindowsAutomatically(true);
        view.setWebChromeClient(new Popups());
        view.setWebViewClient(new Site());
        stack.addView(view);
        view.requestFocus();
        return view;
    }

    private class Popups extends WebChromeClient {
        @Override public boolean onJsPrompt(WebView view, String url, String message,
                                             String value, android.webkit.JsPromptResult result) {
            if (view != top() || keyboard != null || url == null || !local(Uri.parse(url))
                    || !playPage(view.getUrl())
                    || !"ICE-Wing:edit:1".equals(message)) {
                result.cancel();
                return true;
            }
            editing = view;
            keyboard = new GameKeyboard(GameActivity.this, value, GameActivity.this::closeKeyboard);
            screen.addView(keyboard);
            screen.requestApplyInsets();
            keyboard.focusText();
            // Return immediately so the WASM client can still service network messages.
            result.confirm("pending");
            return true;
        }

        @Override public boolean onCreateWindow(WebView view, boolean dialog,
                                                boolean gesture, Message result) {
            if (view != top() || stack.getChildCount() >= 3 || view.getUrl() == null
                    || !view.getUrl().startsWith(PLAY)) return false;
            ((WebView.WebViewTransport) result.obj).setWebView(newWindow());
            result.sendToTarget();
            return true;
        }

        @Override public void onCloseWindow(WebView view) {
            if (view != game) remove(view);
        }
    }

    private static boolean local(Uri url) {
        return "https".equals(url.getScheme()) && HOST.equals(url.getEncodedAuthority());
    }

    private static boolean playPage(String address) {
        if (address == null) return false;
        Uri url = Uri.parse(address);
        return local(url) && "/play/".equals(url.getEncodedPath());
    }

    private void closeKeyboard(String text) {
        if (keyboard == null) return;
        WebView owner = editing;
        editing = null;
        WindowInsetsController controls = getWindow().getInsetsController();
        if (controls != null) controls.hide(WindowInsets.Type.ime());
        screen.removeView(keyboard);
        keyboard = null;
        if (owner == null || owner != top() || !playPage(owner.getUrl())) return;
        owner.requestFocus();
        String argument = text == null ? "null" : JSONObject.quote(text);
        owner.evaluateJavascript("globalThis.icewingNativeText?.(" + argument + ")", null);
    }

    private class Site extends WebViewClient {
        @Override public void onPageFinished(WebView view, String url) {
            if (updates != null && view == game) updates.onMenu();
        }

        @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            if (!request.isForMainFrame()) return true;
            Uri url = request.getUrl();
            if (local(url)) {
                String path = url.getEncodedPath();
                if ("/play/".equals(path) || "/NOTICE".equals(path)) return false;
                if (!"/".equals(path) && !"/bugs".equals(path)) return true;
                url = url.buildUpon().authority("icewing.net").build();
            }
            if ("https".equals(url.getScheme()) && ("icewing.net".equals(url.getEncodedAuthority())
                    || "ko-fi.com".equals(url.getEncodedAuthority()))) {
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE));
                } catch (ActivityNotFoundException missingBrowser) {
                    Toast.makeText(GameActivity.this, "No web browser found.", Toast.LENGTH_SHORT).show();
                }
                // Discard the temporary window for a target=_blank external link.
                if (view != game && (view.getUrl() == null || "about:blank".equals(view.getUrl()))) {
                    view.post(() -> remove(view));
                }
            }
            return true;
        }

        @Override public WebResourceResponse shouldInterceptRequest(WebView view,
                                                                   WebResourceRequest request) {
            Uri url = request.getUrl();
            if (!local(url)) {
                // Allow relay discovery. Real web pages always open in the browser.
                if (!request.isForMainFrame() && "https".equals(url.getScheme())) return null;
                return missing();
            }
            String path = SiteFiles.path(url.getPath());
            if (path == null || !"GET".equals(request.getMethod())) return missing();
            try {
                InputStream bytes = getAssets().open("site/" + path, AssetManager.ACCESS_STREAMING);
                Map<String, String> headers = new HashMap<>();
                headers.put("X-Content-Type-Options", "nosniff");
                headers.put("Cache-Control", "no-store");
                headers.put("Content-Security-Policy", "default-src 'self'; base-uri 'none'; "
                        + "frame-src 'none'; object-src 'none'; form-action 'none'; "
                        + "script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
                        + "connect-src 'self' https: wss:; worker-src 'self' blob:");
                String mime = SiteFiles.mime(path);
                // The launcher decompresses .bin with DecompressionStream itself.
                return new WebResourceResponse(mime, mime.startsWith("text/") ? "UTF-8" : null,
                        200, "OK", headers, bytes);
            } catch (IOException missingFile) {
                return missing();
            }
        }

        private WebResourceResponse missing() {
            return new WebResourceResponse("text/plain", "UTF-8", 404, "Not Found", null, null);
        }

        @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            remove(view);
            if (view == game && !isFinishing() && !isDestroyed()) {
                new AlertDialog.Builder(GameActivity.this)
                        .setMessage("Android closed the game view. Reopen ICE-Wing and resume your save.")
                        .setPositiveButton("Reopen", (dialog, button) -> recreate())
                        .setNegativeButton("Exit", (dialog, button) -> finish())
                        .setCancelable(false).show();
            }
            return true;
        }
    }

    private WebView top() {
        return (WebView) stack.getChildAt(stack.getChildCount() - 1);
    }

    private boolean mainPage() {
        return resumed && !isFinishing() && !isDestroyed() && keyboard == null && top() == game
                && playPage(game.getUrl()) && Uri.parse(game.getUrl()).getFragment() == null;
    }

    // The launcher hides its navigation synchronously before loading the game.
    // Recheck after each asynchronous step so no update dialog can cover a match.
    void atLauncher(Runnable action) {
        if (!mainPage()) return;
        game.evaluateJavascript("!!document.querySelector('#launch:not([hidden]) nav:not([hidden])')",
                visible -> {
                    if ("true".equals(visible) && mainPage()) action.run();
                });
    }

    private void remove(WebView view) {
        if (view.getParent() != stack) return;
        if (view == editing) {
            editing = null;
            closeKeyboard(null);
        }
        stack.removeView(view);
        view.destroy();
        if (top() != null) top().requestFocus();
    }

    private void back() {
        if (keyboard != null) closeKeyboard(null);
        else if (top() != null && top() != game) remove(top());
        else moveTaskToBack(true);
    }

    @Override @SuppressWarnings("deprecation")
    public void onBackPressed() {
        back();
    }

    @Override protected void onPause() {
        resumed = false;
        for (int i = 0; i < stack.getChildCount(); i++) ((WebView) stack.getChildAt(i)).onPause();
        super.onPause();
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        for (int i = 0; i < stack.getChildCount(); i++) ((WebView) stack.getChildAt(i)).onResume();
        if (updates != null) updates.onMenu();
    }

    @Override protected void onDestroy() {
        if (updates != null) updates.close();
        while (top() != null) remove(top());
        super.onDestroy();
    }
}
