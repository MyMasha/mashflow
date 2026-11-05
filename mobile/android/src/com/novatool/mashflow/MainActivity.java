package com.novatool.mashflow;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;

/**
 * The whole app: one Activity hosting a WebView that loads the bundled PWA from
 * the loopback AssetServer. No remote code, no WebView-to-server round trip.
 *
 * Modes handled by the PWA itself:
 *   - PC  : the phone talks to bridge/bridge.py on the LAN (streaming + control)
 *   - GitHub : straight to api.github.com when the PC is off
 */
public class MainActivity extends Activity {

    private AssetServer server;
    private WebView web;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Le débogage WebView expose le localStorage (jeton GitHub) à tout hôte
        // USB : activé pour une compilation débuggable, ou à la demande explicite
        // des outils de vérification lorsque ADB est actif :
        //   adb shell am start --ez webview_debug true -n com.novatool.mashflow/.MainActivity
        boolean debuggable = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        boolean adbEnabled = Settings.Global.getInt(getContentResolver(), Settings.Global.ADB_ENABLED, 0) == 1;
        boolean debugExtra = adbEnabled && getIntent() != null && getIntent().getBooleanExtra("webview_debug", false);
        if ((debuggable || debugExtra) && Build.VERSION.SDK_INT >= 19) {
            WebView.setWebContentsDebuggingEnabled(true);
        }

        try {
            server = new AssetServer(getAssets());
            final int port = server.start();

            web = new WebView(this);
            WebSettings settings = web.getSettings();
            settings.setJavaScriptEnabled(true);
            settings.setDomStorageEnabled(true);
            settings.setDatabaseEnabled(true);
            settings.setJavaScriptCanOpenWindowsAutomatically(false);
            settings.setSupportMultipleWindows(false);
            settings.setLoadWithOverviewMode(false);
            settings.setUseWideViewPort(false);
            settings.setBuiltInZoomControls(false);
            settings.setDisplayZoomControls(false);
            settings.setAllowFileAccess(false);
            settings.setAllowContentAccess(false);
            settings.setCacheMode(WebSettings.LOAD_DEFAULT);
            settings.setMediaPlaybackRequiresUserGesture(false);
            if (Build.VERSION.SDK_INT >= 21) {
                // the LAN bridge speaks plain http on purpose (local network)
                settings.setMixedContentMode(WebSettings.MIXED_CONTENT_ALWAYS_ALLOW);
            }
            settings.setUserAgentString(settings.getUserAgentString() + " MashFlowMobile/1.0.0");

            web.setBackgroundColor(0xFF181818);

            web.setWebViewClient(new WebViewClient() {
                @Override
                public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                    Uri url = request.getUrl();
                    String host = url.getHost();
                    if (host == null || host.equals("127.0.0.1") || host.equals("localhost")) {
                        return false; // keep it inside
                    }
                    // seul http/https sort du WebView (pas d'intent:// arbitraire)
                    String scheme = url.getScheme() != null ? url.getScheme().toLowerCase() : "";
                    if (!scheme.equals("http") && !scheme.equals("https")) {
                        return true;
                    }
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, url));
                    } catch (Exception ignored) {
                    }
                    return true;
                }

                @Override
                public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                    // le renderer peut être tué par Android : sans ça l'écran
                    // reste noir jusqu'au prochain lancement
                    if (view != null) {
                        ViewGroup parent = (ViewGroup) view.getParent();
                        if (parent != null) parent.removeView(view);
                        view.destroy();
                    }
                    recreate();
                    return true;
                }
            });

            web.setWebChromeClient(new WebChromeClient() {
                @Override
                public void onPermissionRequest(final PermissionRequest request) {
                    // micro uniquement pour l'origine locale du serveur d'assets :
                    // accorder caméra/micro à une origine externe serait une faille
                    Uri origin = request.getOrigin();
                    String host = origin != null ? origin.getHost() : null;
                    int originPort = origin != null ? origin.getPort() : -1;
                    if (!"127.0.0.1".equals(host) || originPort != port) {
                        request.deny();
                        return;
                    }
                    List<String> granted = new ArrayList<>();
                    for (String resource : request.getResources()) {
                        if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource)) {
                            granted.add(resource);
                        }
                    }
                    if (granted.isEmpty()) {
                        request.deny();
                        return;
                    }
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            request.grant(granted.toArray(new String[0]));
                        }
                    });
                }
            });

            setContentView(web);
            web.loadUrl("http://127.0.0.1:" + port + "/index.html");
        } catch (Exception error) {
            TextView fallback = new TextView(this);
            fallback.setText("MashFlow n'a pas pu démarrer :\n" + error);
            fallback.setPadding(48, 96, 48, 48);
            fallback.setTextColor(0xFFECECEC);
            fallback.setBackgroundColor(0xFF181818);
            setContentView(fallback, new ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        }
    }

    @Override
    public void onBackPressed() {
        if (web == null) {
            super.onBackPressed();
            return;
        }
        // 1) refermer les surcouches (palette, feuille, tiroir) via le routeur
        web.evaluateJavascript(
                "(function(){try{return window.mashflowBack && window.mashflowBack() ? '1' : '0';}catch(e){return '0';}})()",
                value -> {
                    boolean handled = value != null && value.contains("1");
                    if (handled) return;
                    if (web.canGoBack()) {
                        web.goBack();
                        return;
                    }
                    runOnUiThread(this::exitApp);
                });
    }

    /** `super.onBackPressed()` n'est pas appelable depuis une lambda. */
    private void exitApp() {
        super.onBackPressed();
    }

    @Override
    protected void onPause() {
        if (web != null) web.onPause();
        super.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (web != null) web.onResume();
    }

    @Override
    protected void onDestroy() {
        if (server != null) server.stop();
        if (web != null) {
            web.stopLoading();
            ViewGroup parent = (ViewGroup) web.getParent();
            if (parent != null) parent.removeView(web);
            web.destroy();
            web = null;
        }
        super.onDestroy();
    }
}
