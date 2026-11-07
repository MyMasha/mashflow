package com.novatool.mashflow;

import android.app.Activity;
import android.app.ActivityManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

/**
 * Coquille Android de MashFlow Mobile : serveur d'assets local + WebView + pont
 * natif {@code window.MashFlowNative}.
 *
 * Le pont natif existe pour trois choses que le WebView ne sait pas faire :
 *
 *  1. CONSERVER LES RÉGLAGES. Le {@code localStorage} est indexé par origine et
 *     l'app est servie en loopback : un repli de port (47821 -> 47822) ou un
 *     nettoyage du WebView vide le {@code localStorage}, donc la clé API et le
 *     jeton GitHub disparaissent. Le miroir ci-dessous (SharedPreferences +
 *     fichier dans {@code getFilesDir()}) survit aux mises à jour de l'APK, au
 *     port et au cache WebView.
 *
 *  2. INSTALLER UNE MISE À JOUR. Un APK ne s'installe que par Intent système ;
 *     {@link NativeBridge#installApk} télécharge (avec le jeton GitHub si le
 *     dépôt est privé) puis ouvre l'installeur via {@link ApkProvider}.
 *
 *  3. Coller/copier de façon fiable (export/import des réglages).
 */
public class MainActivity extends Activity {

    /** Nom exposé au WebView — doit rester aligné avec app/js/lib/native.js. */
    static final String BRIDGE_NAME = "MashFlowNative";
    static final String PREFS = "mashflow.native";
    static final String MIRROR_PREF_KEY = "settings.mirror";
    static final String MIRROR_FILE = "mashflow-settings.json";
    static final String UPDATE_DIR = "updates";

    private AssetServer server;
    private WebView web;
    private final Handler ui = new Handler(Looper.getMainLooper());

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Le débogage WebView expose le localStorage (jeton GitHub, clé API) à tout hôte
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
                settings.setMixedContentMode(WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE);
            }
            settings.setUserAgentString(settings.getUserAgentString() + " MashFlowMobile/" + versionName());

            web.setBackgroundColor(0xFF181818);

            // Le pont doit exister AVANT le chargement de la page : main.js lit le
            // miroir natif dès le boot pour restaurer la clé API.
            web.addJavascriptInterface(new NativeBridge(), BRIDGE_NAME);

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
            String initialHash = resolveInitialHash(getIntent());
            web.loadUrl("http://127.0.0.1:" + port + "/index.html" + initialHash);
            registerLauncherShortcuts();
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
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        String hash = resolveInitialHash(intent);
        if (web != null && !hash.isEmpty()) {
            web.evaluateJavascript(
                    "(function(){try{location.hash=\"" + escapeJson(hash) + "\";}catch(e){}})()",
                    null);
        }
    }

    private String resolveInitialHash(Intent intent) {
        if (intent == null) return "";
        Uri data = intent.getData();
        if (data != null && "mashflow".equalsIgnoreCase(data.getScheme())) {
            String host = data.getHost() != null ? data.getHost().toLowerCase() : "";
            if ("project".equals(host) || "history".equals(host)) return "#/history";
            if ("settings".equals(host)) return "#/settings";
            return "#/chat";
        }
        return "";
    }

    /**
     * Publie les raccourcis dynamiques Android 7.1+ (ShortcutManager) afin que
     * Pixel Launcher et Android System Intelligence ré-indexent immédiatement
     * « MashFlow » dans la barre de recherche d'applications du téléphone.
     */
    private void registerLauncherShortcuts() {
        if (Build.VERSION.SDK_INT < 25) return;
        try {
            ShortcutManager sm = getSystemService(ShortcutManager.class);
            if (sm == null) return;
            List<ShortcutInfo> list = new ArrayList<>();

            Intent chatIntent = new Intent(Intent.ACTION_VIEW, Uri.parse("mashflow://chat"), this, MainActivity.class);
            list.add(new ShortcutInfo.Builder(this, "dyn_chat")
                    .setShortLabel("MashFlow Chat")
                    .setLongLabel("MashFlow — Nouveau chat IA")
                    .setIcon(Icon.createWithResource(this, R.drawable.ic_launcher))
                    .setIntent(chatIntent)
                    .build());

            Intent projIntent = new Intent(Intent.ACTION_VIEW, Uri.parse("mashflow://project"), this, MainActivity.class);
            list.add(new ShortcutInfo.Builder(this, "dyn_projects")
                    .setShortLabel("MashFlow Project")
                    .setLongLabel("MashFlow — Projets et historique")
                    .setIcon(Icon.createWithResource(this, R.drawable.ic_launcher))
                    .setIntent(projIntent)
                    .build());

            sm.setDynamicShortcuts(list);
        } catch (Throwable ignored) {
        }
    }

    /* ------------------------------------------------------------ utilitaires --- */

    /** versionName réel de l'APK (lu dans le manifeste, jamais codé en dur). */
    private String versionName() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            if (info.versionName != null) return info.versionName;
        } catch (Exception ignored) {
        }
        return "0";
    }

    private int versionCode() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            if (Build.VERSION.SDK_INT >= 28) return (int) info.getLongVersionCode();
            return info.versionCode;
        } catch (Exception ignored) {
            return 0;
        }
    }

    private static String escapeJson(String value) {
        if (value == null) return "";
        StringBuilder out = new StringBuilder(value.length() + 16);
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            switch (c) {
                case '"': out.append("\\\""); break;
                case '\\': out.append("\\\\"); break;
                case '\n': out.append("\\n"); break;
                case '\r': out.append("\\r"); break;
                case '\t': out.append("\\t"); break;
                default:
                    if (c < 0x20) out.append(String.format("\\u%04x", (int) c));
                    else out.append(c);
            }
        }
        return out.toString();
    }

    /** Envoie un événement au JS : window.dispatchEvent(new CustomEvent('mashflow:update', {detail})) */
    private void emitUpdateEvent(String phase, int percent, String message, String version) {
        final String js = "(function(){try{var d={phase:\"" + escapeJson(phase) + "\",percent:" + percent
                + ",message:\"" + escapeJson(message) + "\",version:\"" + escapeJson(version) + "\"};"
                + "window.dispatchEvent(new CustomEvent('mashflow:update',{detail:d}));}catch(e){}})()";
        ui.post(new Runnable() {
            @Override
            public void run() {
                if (web != null) web.evaluateJavascript(js, null);
            }
        });
    }

    /* ---------------------------------------------------------- pont natif --- */

    /** Objet exposé au WebView sous le nom {@code window.MashFlowNative}. */
    public class NativeBridge {

        /** Identité de l'app : version installée, appareil, niveau d'API. */
        @JavascriptInterface
        public String info() {
            JSONObject out = new JSONObject();
            try {
                out.put("native", true);
                out.put("versionName", versionName());
                out.put("versionCode", versionCode());
                out.put("packageName", getPackageName());
                out.put("sdk", Build.VERSION.SDK_INT);
                out.put("device", Build.MANUFACTURER + " " + Build.MODEL);
                ActivityManager am = (ActivityManager) getSystemService(Context.ACTIVITY_SERVICE);
                if (am != null) {
                    ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
                    am.getMemoryInfo(mi);
                    out.put("ramMb", mi.totalMem / (1024 * 1024));
                }
            } catch (Exception ignored) {
            }
            return out.toString();
        }

        /**
         * Miroir des réglages : {@code {"savedAt":<ms>,"settings":{...}}}.
         * Chaîne vide s'il n'y a jamais eu d'écriture.
         */
        @JavascriptInterface
        public String readSettings() {
            try {
                SharedPreferences prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE);
                String mirrored = prefs.getString(MIRROR_PREF_KEY, null);
                // second filet : le fichier survit à une corruption de SharedPreferences
                String fromFile = readMirrorFile();
                if (mirrored == null || mirrored.length() < 2) return fromFile == null ? "" : fromFile;
                if (fromFile == null || fromFile.length() < 2) return mirrored;
                long a = stampOf(mirrored);
                long b = stampOf(fromFile);
                return b > a ? fromFile : mirrored;
            } catch (Exception error) {
                Log.w("MashFlow", "readSettings: " + error);
                return "";
            }
        }

        /**
         * Écrit le miroir. {@code commit()} (et non {@code apply()}) : l'écriture
         * doit être sur disque avant que l'utilisateur ne ferme l'app.
         */
        @JavascriptInterface
        public boolean writeSettings(String json) {
            if (json == null || json.length() < 2) return false;
            try {
                JSONObject parsed = new JSONObject(json);
                if (parsed.optJSONObject("settings") == null) return false;
            } catch (Exception error) {
                Log.w("MashFlow", "writeSettings: JSON invalide");
                return false;
            }
            try {
                SharedPreferences prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE);
                boolean ok = prefs.edit().putString(MIRROR_PREF_KEY, json).commit();
                writeMirrorFile(json);
                return ok;
            } catch (Exception error) {
                Log.w("MashFlow", "writeSettings: " + error);
                return false;
            }
        }

        @JavascriptInterface
        public boolean clearSettings() {
            try {
                getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(MIRROR_PREF_KEY).commit();
                File f = new File(getFilesDir(), MIRROR_FILE);
                if (f.exists()) f.delete();
                return true;
            } catch (Exception error) {
                return false;
            }
        }

        @JavascriptInterface
        public boolean copyText(String text) {
            try {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm == null || text == null) return false;
                cm.setPrimaryClip(ClipData.newPlainText("MashFlow", text));
                return true;
            } catch (Exception error) {
                return false;
            }
        }

        @JavascriptInterface
        public String readText() {
            try {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm == null || !cm.hasPrimaryClip() || cm.getPrimaryClip() == null) return "";
                ClipData.Item item = cm.getPrimaryClip().getItemAt(0);
                CharSequence text = item == null ? null : item.coerceToText(MainActivity.this);
                return text == null ? "" : text.toString();
            } catch (Exception error) {
                return "";
            }
        }

        /** Ouvre une URL http/https externe dans le navigateur système (OAuth, GitHub, etc.). */
        @JavascriptInterface
        public boolean openExternalUrl(String url) {
            if (url == null) return false;
            String trimmed = url.trim();
            if (!trimmed.startsWith("https://") && !trimmed.startsWith("http://")) return false;
            try {
                Intent view = new Intent(Intent.ACTION_VIEW, Uri.parse(trimmed));
                view.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                startActivity(view);
                return true;
            } catch (Exception error) {
                Log.w("MashFlow", "openExternalUrl: " + error);
                return false;
            }
        }

        /** « Installer des applications inconnues » accordé à MashFlow ? */
        @JavascriptInterface
        public boolean canInstallApk() {
            try {
                if (Build.VERSION.SDK_INT >= 26) return getPackageManager().canRequestPackageInstalls();
                return true;
            } catch (Exception error) {
                return false;
            }
        }

        @JavascriptInterface
        public boolean openInstallPermission() {
            try {
                if (Build.VERSION.SDK_INT >= 26) {
                    Intent intent = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES);
                    intent.setData(Uri.parse("package:" + getPackageName()));
                    startActivity(intent);
                    return true;
                }
                return false;
            } catch (Exception error) {
                return false;
            }
        }

        /** Ajoute des fichiers .apk au partage (sans androidx : voir ApkProvider). */
        @JavascriptInterface
        public void installApk(String url, String version, String headersJson) {
            downloadApk(url, version, headersJson);
        }

        /** Rouvre l'activité (après import de réglages). */
        @JavascriptInterface
        public void restartApp(int delayMs) {
            ui.postDelayed(new Runnable() {
                @Override
                public void run() {
                    Intent intent = new Intent(MainActivity.this, MainActivity.class);
                    intent.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_NEW_TASK);
                    finish();
                    startActivity(intent);
                    Runtime.getRuntime().exit(0);
                }
            }, Math.max(0, delayMs));
        }
    }

    /* ------------------------------------------------------ fichiers miroir --- */

    private String readMirrorFile() {
        File file = new File(getFilesDir(), MIRROR_FILE);
        if (!file.exists()) return null;
        try (InputStream in = new java.io.FileInputStream(file)) {
            byte[] buf = new byte[(int) file.length()];
            int read = 0;
            while (read < buf.length) {
                int n = in.read(buf, read, buf.length - read);
                if (n < 0) break;
                read += n;
            }
            return new String(buf, 0, read, "UTF-8");
        } catch (Exception error) {
            return null;
        }
    }

    private void writeMirrorFile(String json) {
        File file = new File(getFilesDir(), MIRROR_FILE);
        File tmp = new File(getFilesDir(), MIRROR_FILE + ".tmp");
        try (OutputStream out = new FileOutputStream(tmp)) {
            out.write(json.getBytes("UTF-8"));
            out.flush();
        } catch (Exception error) {
            Log.w("MashFlow", "writeMirrorFile: " + error);
            return;
        }
        // remplacement atomique : jamais de miroir tronqué
        if (!tmp.renameTo(file)) {
            if (file.exists()) file.delete();
            tmp.renameTo(file);
        }
        file.setReadable(false, false);
        file.setReadable(true, true);
        file.setWritable(false, false);
        file.setWritable(true, true);
    }

    private static long stampOf(String json) {
        try {
            return new JSONObject(json).optLong("savedAt", 0L);
        } catch (Exception error) {
            return 0L;
        }
    }

    /* ------------------------------------------------- téléchargement d'APK --- */

    /**
     * Télécharge l'APK dans {@code cacheDir/updates} puis ouvre l'installeur.
     * Les en-têtes (jeton GitHub d'un dépôt privé) sont rejoués tels quels.
     */
    private void downloadApk(final String rawUrl, final String version, final String headersJson) {
        if (rawUrl == null || rawUrl.isEmpty()) {
            emitUpdateEvent("error", 0, "URL vide", version);
            return;
        }
        final String safeVersion = version == null ? "" : version.replaceAll("[^0-9A-Za-z._-]", "");
        new Thread(new Runnable() {
            @Override
            public void run() {
                File target = null;
                try {
                    URL parsedUrl = new URL(rawUrl);
                    if (!"https".equalsIgnoreCase(parsedUrl.getProtocol())) {
                        emitUpdateEvent("error", 0, "HTTPS requis pour télécharger l'APK", safeVersion);
                        return;
                    }
                    String host = parsedUrl.getHost() != null ? parsedUrl.getHost().toLowerCase() : "";
                    boolean trustedHost = host.equals("github.com")
                            || host.equals("api.github.com")
                            || host.endsWith(".github.com")
                            || host.endsWith(".githubusercontent.com");
                    if (!trustedHost) {
                        emitUpdateEvent("error", 0, "Hôte APK non autorisé : " + host, safeVersion);
                        return;
                    }
                    HttpURLConnection conn = (HttpURLConnection) parsedUrl.openConnection();
                    conn.setInstanceFollowRedirects(true);
                    conn.setConnectTimeout(20000);
                    conn.setReadTimeout(60000);
                    conn.setRequestProperty("User-Agent", "MashFlowMobile/" + versionName());
                    if (headersJson != null && headersJson.length() > 2) {
                        JSONObject headers = new JSONObject(headersJson);
                        Iterator<String> keys = headers.keys();
                        while (keys.hasNext()) {
                            String key = keys.next();
                            conn.setRequestProperty(key, headers.optString(key, ""));
                        }
                    }
                    conn.connect();
                    int code = conn.getResponseCode();
                    if (code < 200 || code >= 300) {
                        emitUpdateEvent("error", 0, "GitHub HTTP " + code, safeVersion);
                        return;
                    }
                    long total = conn.getContentLengthLong();
                    File dir = new File(getCacheDir(), UPDATE_DIR);
                    if (!dir.exists() && !dir.mkdirs()) {
                        emitUpdateEvent("error", 0, "dossier de téléchargement refusé", safeVersion);
                        return;
                    }
                    target = new File(dir, "MashFlow-Mobile-" + (safeVersion.isEmpty() ? "update" : safeVersion) + ".apk");
                    String baseDir = dir.getCanonicalPath() + File.separator;
                    if (!target.getCanonicalPath().startsWith(baseDir)) {
                        emitUpdateEvent("error", 0, "chemin APK invalide", safeVersion);
                        return;
                    }
                    File partial = new File(dir, target.getName() + ".part");
                    long done = 0;
                    int lastPercent = -1;
                    try (InputStream in = conn.getInputStream();
                         OutputStream out = new FileOutputStream(partial)) {
                        byte[] buffer = new byte[64 * 1024];
                        int read;
                        while ((read = in.read(buffer)) > 0) {
                            out.write(buffer, 0, read);
                            done += read;
                            if (total > 0) {
                                int percent = (int) (done * 100 / total);
                                if (percent != lastPercent) {
                                    lastPercent = percent;
                                    emitUpdateEvent("download", percent, "", version);
                                }
                            }
                        }
                        out.flush();
                    }
                    if (partial.length() < 1024) {
                        partial.delete();
                        emitUpdateEvent("error", 0, "fichier reçu invalide", version);
                        return;
                    }
                    if (target.exists()) target.delete();
                    if (!partial.renameTo(target)) {
                        emitUpdateEvent("error", 0, "écriture impossible", version);
                        return;
                    }
                    emitUpdateEvent("ready", 100, target.getName(), version);
                    launchInstaller(target);
                } catch (Exception error) {
                    Log.w("MashFlow", "downloadApk: " + error);
                    emitUpdateEvent("error", 0, String.valueOf(error.getMessage()), version);
                }
            }
        }, "mashflow-update").start();
    }

    /** Ouvre l'installeur système sur l'APK téléchargé. */
    private boolean launchInstaller(File apk) {
        try {
            if (Build.VERSION.SDK_INT >= 26 && !getPackageManager().canRequestPackageInstalls()) {
                openInstallPermissionFromUi();
                emitUpdateEvent("error", 0, "autorisez « installer des applications inconnues »", "");
                return false;
            }
            Uri uri = ApkProvider.uriFor(apk);
            Intent intent = new Intent(Intent.ACTION_VIEW);
            intent.setDataAndType(uri, ApkProvider.MIME);
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            ui.post(new Runnable() {
                @Override
                public void run() {
                    try {
                        startActivity(intent);
                    } catch (Exception error) {
                        Toast.makeText(MainActivity.this, "Installeur indisponible : " + error, Toast.LENGTH_LONG).show();
                    }
                }
            });
            return true;
        } catch (Exception error) {
            Log.w("MashFlow", "launchInstaller: " + error);
            return false;
        }
    }

    private void openInstallPermissionFromUi() {
        ui.post(new Runnable() {
            @Override
            public void run() {
                try {
                    Intent intent = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES);
                    intent.setData(Uri.parse("package:" + getPackageName()));
                    startActivity(intent);
                } catch (Exception ignored) {
                }
            }
        });
    }

    /* ------------------------------------------------------------- cycle de vie --- */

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
