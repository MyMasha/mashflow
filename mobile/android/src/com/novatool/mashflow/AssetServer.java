package com.novatool.mashflow;

import android.content.res.AssetManager;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URLDecoder;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.ThreadFactory;

/**
 * Minimal static HTTP server bound to 127.0.0.1 that serves the PWA bundled in
 * assets/. Using a real http:// origin (instead of file://) gives the WebView a
 * secure context, so localStorage, fetch() and the service worker behave exactly
 * like in a browser.
 */
public final class AssetServer {

    /**
     * Port fixe de préférence : l'origine `http://127.0.0.1:<port>` est la clé
     * du localStorage. Avec un port aléatoire (0), TOUS les réglages (jeton
     * GitHub, code d'appairage, thème, langue) disparaissaient à chaque
     * lancement, puisque l'origine changeait.
     */
    private static final int[] CANDIDATE_PORTS = {47821, 47822, 47823, 47824, 47825};
    private static final int WORKER_THREADS = 8;

    private static final Map<String, String> MIME = new HashMap<>();

    static {
        MIME.put("html", "text/html; charset=utf-8");
        MIME.put("js", "text/javascript; charset=utf-8");
        MIME.put("mjs", "text/javascript; charset=utf-8");
        MIME.put("css", "text/css; charset=utf-8");
        MIME.put("json", "application/json; charset=utf-8");
        MIME.put("webmanifest", "application/manifest+json; charset=utf-8");
        MIME.put("svg", "image/svg+xml");
        MIME.put("png", "image/png");
        MIME.put("jpg", "image/jpeg");
        MIME.put("jpeg", "image/jpeg");
        MIME.put("ico", "image/x-icon");
        MIME.put("woff2", "font/woff2");
        MIME.put("txt", "text/plain; charset=utf-8");
        MIME.put("md", "text/markdown; charset=utf-8");
    }

    private final AssetManager assets;
    private ServerSocket server;
    private Thread acceptor;
    private ExecutorService pool;
    private volatile boolean running;
    private int port;

    public AssetServer(AssetManager assets) {
        this.assets = assets;
    }

    public int start() throws IOException {
        InetAddress loopback = InetAddress.getByName("127.0.0.1");
        for (int candidate : CANDIDATE_PORTS) {
            try {
                server = new ServerSocket(candidate, 32, loopback);
                break;
            } catch (IOException busy) {
                server = null;
            }
        }
        if (server == null) {
            // dernier recours : port éphémère (les réglages ne survivront pas)
            server = new ServerSocket(0, 32, loopback);
        }
        port = server.getLocalPort();
        running = true;
        pool = Executors.newFixedThreadPool(WORKER_THREADS, new ThreadFactory() {
            @Override
            public Thread newThread(Runnable r) {
                Thread t = new Thread(r, "mashflow-asset");
                t.setDaemon(true);
                return t;
            }
        });
        acceptor = new Thread(new Runnable() {
            @Override
            public void run() {
                while (running) {
                    try {
                        final Socket client = server.accept();
                        try {
                            pool.execute(new Runnable() {
                                @Override
                                public void run() {
                                    handle(client);
                                }
                            });
                        } catch (RejectedExecutionException rejected) {
                            try {
                                client.close();
                            } catch (IOException ignored) {
                            }
                        }
                    } catch (IOException e) {
                        break;
                    }
                }
            }
        }, "mashflow-asset-acceptor");
        acceptor.setDaemon(true);
        acceptor.start();
        return port;
    }

    public void stop() {
        running = false;
        if (pool != null) {
            pool.shutdownNow();
        }
        try {
            if (server != null) server.close();
        } catch (IOException ignored) {
        }
    }

    public int getPort() {
        return port;
    }

    private void handle(Socket client) {
        try {
            client.setSoTimeout(15000);
            BufferedReader reader = new BufferedReader(new InputStreamReader(client.getInputStream(), "UTF-8"));
            String requestLine = reader.readLine();
            if (requestLine == null) {
                client.close();
                return;
            }
            String[] parts = requestLine.split(" ");
            String method = parts.length > 0 ? parts[0] : "GET";
            String target = parts.length > 1 ? parts[1] : "/";
            boolean isOAuthCallback = "GET".equalsIgnoreCase(method)
                    && (target.startsWith("/oauth2callback") || target.startsWith("/oauth/callback"));

            // inspect headers for cross-site / DNS-rebinding protection
            boolean crossSite = false;
            boolean hostValid = false;
            String line;
            while ((line = reader.readLine()) != null && line.length() > 0) {
                String lower = line.toLowerCase(Locale.ROOT);
                if (lower.startsWith("sec-fetch-site:")) {
                    String val = lower.substring("sec-fetch-site:".length()).trim();
                    if ("cross-site".equals(val) && !isOAuthCallback) {
                        crossSite = true;
                    }
                } else if (lower.startsWith("host:")) {
                    String hostVal = lower.substring("host:".length()).trim();
                    if (hostVal.equals("127.0.0.1")
                            || hostVal.equals("localhost")
                            || hostVal.equals("127.0.0.1:" + port)
                            || hostVal.equals("localhost:" + port)) {
                        hostValid = true;
                    }
                }
            }
            if (crossSite || !hostValid) {
                writeText(client, 403, "forbidden");
                return;
            }

            // strip query / fragment
            int q = target.indexOf('?');
            if (q >= 0) target = target.substring(0, q);
            try {
                target = URLDecoder.decode(target, "UTF-8");
            } catch (Exception ignored) {
                // garde la cible brute
            }
            if (target.endsWith("/")) target = target + "index.html";
            if (target.startsWith("/")) target = target.substring(1);
            if (target.length() == 0) target = "index.html";

            // no traversal out of assets/
            String path = target.replace('\\', '/');
            while (path.startsWith("../")) path = path.substring(3);
            if (path.contains("..")) {
                writeText(client, 403, "forbidden");
                return;
            }

            byte[] body = readAsset(path);
            if (body == null) {
                // aapt2 (Windows) peut encoder les sous-dossiers avec des antislashs
                body = readAsset(path.replace('/', '\\'));
            }
            if (body == null) {
                // Un asset manquant doit être un 404, pas du HTML : sinon le
                // WebView refuse le module (« MIME type of text/html ») et le
                // service worker met ce HTML en cache sous la clé du .js.
                int slash = path.lastIndexOf('/');
                String last = slash >= 0 ? path.substring(slash + 1) : path;
                if (last.indexOf('.') >= 0) {
                    writeText(client, 404, "not found");
                    return;
                }
                // route SPA inconnue -> coquille
                body = readAsset("index.html");
                path = "index.html";
            }
            if (body == null) {
                writeText(client, 404, "not found");
                return;
            }

            String mime = mimeOf(path);
            OutputStream out = client.getOutputStream();
            String head = "HTTP/1.1 200 OK\r\n"
                    + "Content-Type: " + mime + "\r\n"
                    + "Content-Length: " + body.length + "\r\n"
                    + "X-Content-Type-Options: nosniff\r\n"
                    + "Cache-Control: no-cache\r\n"
                    + "Connection: close\r\n\r\n";
            out.write(head.getBytes("UTF-8"));
            if (!"HEAD".equals(method)) out.write(body);
            out.flush();
        } catch (IOException ignored) {
            // client went away
        } finally {
            try {
                client.close();
            } catch (IOException ignored) {
            }
        }
    }

    private byte[] readAsset(String path) {
        InputStream in = null;
        try {
            in = assets.open(path, AssetManager.ACCESS_STREAMING);
            ByteArrayOutputStream buffer = new ByteArrayOutputStream(Math.max(1024, in.available()));
            byte[] chunk = new byte[16384];
            int read;
            while ((read = in.read(chunk)) > 0) buffer.write(chunk, 0, read);
            return buffer.toByteArray();
        } catch (IOException e) {
            return null;
        } finally {
            if (in != null) {
                try {
                    in.close();
                } catch (IOException ignored) {
                }
            }
        }
    }

    private void writeText(Socket client, int status, String text) throws IOException {
        byte[] body = text.getBytes("UTF-8");
        OutputStream out = client.getOutputStream();
        String head = "HTTP/1.1 " + status + " Error\r\n"
                + "Content-Type: text/plain; charset=utf-8\r\n"
                + "Content-Length: " + body.length + "\r\n"
                + "X-Content-Type-Options: nosniff\r\n"
                + "Connection: close\r\n\r\n";
        out.write(head.getBytes("UTF-8"));
        out.write(body);
        out.flush();
    }

    private String mimeOf(String path) {
        int dot = path.lastIndexOf('.');
        if (dot < 0) return "application/octet-stream";
        String ext = path.substring(dot + 1).toLowerCase(Locale.US);
        String mime = MIME.get(ext);
        return mime != null ? mime : "application/octet-stream";
    }
}
