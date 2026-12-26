package com.freektweak.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONObject;

import java.net.ServerSocket;

import libXray.LibXray;

/**
 * Runs Xray inside the same process and exposes it through a loopback SOCKS inbound.
 * FreekTweak keeps UID attribution and policy enforcement before traffic reaches Xray.
 */
public final class XrayManager {
    private static final String TAG = "XrayManager";
    private static final int API_VERSION = 3;
    private static XrayManager instance;

    public interface FdProtector { boolean protect(int fd); }

    private final SharedPreferences prefs;
    private volatile boolean enabled;
    private volatile int socksPort;
    private volatile boolean registered;
    private volatile FdProtector protector;

    private XrayManager(Context context) {
        prefs = context.getApplicationContext().getSharedPreferences("freektweak_xray", Context.MODE_PRIVATE);
    }

    public static synchronized XrayManager get(Context context) {
        if (instance == null) instance = new XrayManager(context);
        return instance;
    }

    public boolean enabled() { return prefs.getBoolean("enabled", false); }
    public void setEnabled(boolean value) { prefs.edit().putBoolean("enabled", value).apply(); }
    public String configText() { return prefs.getString("config", ""); }
    public void setConfigText(String value) { prefs.edit().putString("config", value).apply(); }
    public String profileName() { return prefs.getString("profile_name", ""); }
    public void setProfileName(String value) { prefs.edit().putString("profile_name", value).apply(); }
    public int socksPort() { return socksPort; }
    public boolean active() { return enabled && xrayRunning(); }

    public synchronized void start(FdProtector fdProtector) throws Exception {
        if (!enabled()) throw new IllegalStateException("Xray выключен");
        String input = configText().trim();
        if (input.isEmpty()) throw new IllegalStateException("Xray конфигурация пустая");
        protector = fdProtector;
        registerProtector();
        if (xrayRunning()) stopXray();

        socksPort = freePort();
        String xrayJson = prepareConfig(input, socksPort);
        invoke("testXray", new JSONObject().put("xrayJson", xrayJson));
        invoke("runXray", new JSONObject().put("xrayJson", xrayJson));
        Log.i(TAG, "Xray started on 127.0.0.1:" + socksPort);
    }

    public void validateConfig(String input) throws Exception {
        String xrayJson = prepareConfig(input.trim(), freePort());
        invoke("testXray", new JSONObject().put("xrayJson", xrayJson));
    }

    public synchronized void stop() {
        try { stopXray(); } catch (Throwable ignored) {}
    }

    private void registerProtector() {
        if (registered || protector == null) return;
        LibXray.registerDialerController(fd -> protector.protect((int) fd));
        LibXray.registerListenerController(fd -> protector.protect((int) fd));
        registered = true;
    }

    private static int freePort() throws Exception {
        try (ServerSocket socket = new ServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1"))) {
            return socket.getLocalPort();
        }
    }

    /** Accepts raw Xray JSON or share/subscription text and returns complete runnable JSON. */
    private static String prepareConfig(String input, int port) throws Exception {
        String decoded = input;
        if (!input.startsWith("{") && !input.startsWith("[")) {
            JSONObject decode = invoke("decodeSubscriptionText", new JSONObject().put("text", input));
            String text = decode.optString("text", input).trim();
            decoded = text.isEmpty() ? input : text;
        }

        JSONObject config;
        if (decoded.startsWith("[")) {
            JSONArray array = new JSONArray(decoded);
            if (array.length() == 0) throw new IllegalStateException("пустая подписка");
            config = array.getJSONObject(0);
        } else if (decoded.startsWith("{")) {
            config = new JSONObject(decoded);
        } else {
            JSONObject converted = invoke("convertShareLinksToXrayJson", new JSONObject().put("text", decoded));
            config = converted;
        }

        if (!config.has("outbounds")) throw new IllegalStateException("в конфигурации нет outbounds");
        config.remove("inbounds");
        config.remove("inbound");
        config.remove("inboundDetour");

        JSONObject settings = new JSONObject()
                .put("auth", "noauth")
                .put("udp", true);
        JSONObject sniffing = new JSONObject()
                .put("enabled", true)
                .put("destOverride", new JSONArray().put("http").put("tls").put("quic"));
        JSONObject inbound = new JSONObject()
                .put("tag", "freektweak-in")
                .put("listen", "127.0.0.1")
                .put("port", port)
                .put("protocol", "socks")
                .put("settings", settings)
                .put("sniffing", sniffing);
        config.put("inbounds", new JSONArray().put(inbound));
        if (!config.has("log")) config.put("log", new JSONObject().put("loglevel", "warning"));
        return config.toString();
    }

    private static boolean xrayRunning() {
        try {
            JSONObject data = invoke("getXrayState", new JSONObject());
            return data.optBoolean("running", false);
        } catch (Throwable ignored) {
            return false;
        }
    }

    public static String version() {
        try {
            JSONObject data = invoke("xrayVersion", new JSONObject());
            return data.optString("version", "?");
        } catch (Throwable t) {
            return "недоступен";
        }
    }

    private static void stopXray() throws Exception {
        invoke("stopXray", new JSONObject());
    }

    private static JSONObject invoke(String method, JSONObject payload) throws Exception {
        JSONObject request = new JSONObject()
                .put("apiVersion", API_VERSION)
                .put("method", method)
                .put("payload", payload);
        JSONObject response = new JSONObject(LibXray.invoke(request.toString()));
        if (!response.optBoolean("success", false)) {
            throw new IllegalStateException(response.optString("error", "Xray error"));
        }
        JSONObject data = response.optJSONObject("data");
        return data == null ? new JSONObject() : data;
    }
}
