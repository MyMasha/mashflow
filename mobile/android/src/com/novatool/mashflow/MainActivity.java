package com.novatool.mashflow;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.ViewGroup;
import android.webkit.PermissionRequest;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.TextView;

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
        if (Build.VERSION.SDK_INT >= 19) {
            WebView.setWebContentsDebuggingEnabled(true);
        }

        try {
            server = new AssetServer(getAssets());
            int port = server.start();

            web = new WebView(this);
            WebSettings settings = web.getSettings();
            settings.setJavaScriptEnabled(true);
            settings.setDomStorageEnabled(true);
            settings.setDatabaseEnabled(true);
            settings.setJavaScriptCanOpenWindowsAutomatically(true);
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
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, url));
                    } catch (Exception ignored) {
                    }
                    return true;
                }
            });

            web.setWebChromeClient(new WebChromeClient() {
                @Override
                public void onPermissionRequest(final PermissionRequest request) {
                    // allow mic for voice dictation when the page asks for it
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            request.grant(request.getResources());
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
        if (web != null && web.canGoBack()) {
            web.goBack();
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (server != null) server.stop();
        if (web != null) {
            web.loadUrl("about:blank");
            web.destroy();
        }
        super.onDestroy();
    }
}
