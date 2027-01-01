package com.freektweak.mobile

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import libXray.LibXray
import org.json.JSONArray
import org.json.JSONObject
import java.net.InetAddress
import java.net.ServerSocket

/**
 * Runs Xray inside the same process and exposes it through a loopback SOCKS inbound.
 * FreekTweak keeps UID attribution and policy enforcement before traffic reaches Xray.
 */
class XrayManager private constructor(context: Context) {
    fun interface FdProtector {
        fun protect(fd: Int): Boolean
    }

    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences("freektweak_xray", Context.MODE_PRIVATE)

    @Volatile
    private var socksPort = 0

    @Volatile
    private var registered = false

    @Volatile
    private var protector: FdProtector? = null

    fun enabled() = prefs.getBoolean("enabled", false)
    fun setEnabled(value: Boolean) = prefs.edit().putBoolean("enabled", value).apply()
    fun configText(): String = prefs.getString("config", "") ?: ""
    fun setConfigText(value: String) = prefs.edit().putString("config", value).apply()
    fun profileName(): String = prefs.getString("profile_name", "") ?: ""
    fun setProfileName(value: String) = prefs.edit().putString("profile_name", value).apply()
    fun socksPort() = socksPort
    fun active() = enabled() && xrayRunning()

    @Synchronized
    @Throws(Exception::class)
    fun start(fdProtector: FdProtector) {
        if (!enabled()) throw IllegalStateException("Xray выключен")
        val input = configText().trim()
        if (input.isEmpty()) throw IllegalStateException("Xray конфигурация пустая")
        protector = fdProtector
        registerProtector()
        if (xrayRunning()) stopXray()

        socksPort = freePort()
        val xrayJson = prepareConfig(input, socksPort)
        invoke("testXray", JSONObject().put("xrayJson", xrayJson))
        invoke("runXray", JSONObject().put("xrayJson", xrayJson))
        Log.i(TAG, "Xray started on 127.0.0.1:$socksPort")
    }

    @Throws(Exception::class)
    fun validateConfig(input: String) {
        val xrayJson = prepareConfig(input.trim(), freePort())
        invoke("testXray", JSONObject().put("xrayJson", xrayJson))
    }

    @Synchronized
    fun stop() {
        try {
            stopXray()
        } catch (_: Throwable) {
        }
    }

    private fun registerProtector() {
        val prot = protector
        if (registered || prot == null) return
        LibXray.registerDialerController { fd -> prot.protect(fd.toInt()) }
        LibXray.registerListenerController { fd -> prot.protect(fd.toInt()) }
        registered = true
    }

    companion object {
        private const val TAG = "XrayManager"
        private const val API_VERSION = 3

        @Volatile
        private var instance: XrayManager? = null

        @JvmStatic
        @Synchronized
        fun get(context: Context): XrayManager {
            instance?.let { return it }
            val created = XrayManager(context)
            instance = created
            return created
        }

        @Throws(Exception::class)
        private fun freePort(): Int {
            ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { socket ->
                return socket.localPort
            }
        }

        /** Accepts raw Xray JSON or share/subscription text and returns complete runnable JSON. */
        @Throws(Exception::class)
        private fun prepareConfig(input: String, port: Int): String {
            var decoded = input
            if (!input.startsWith("{") && !input.startsWith("[")) {
                val decode = invoke("decodeSubscriptionText", JSONObject().put("text", input))
                val text = decode.optString("text", input).trim()
                decoded = text.ifEmpty { input }
            }

            val config: JSONObject = when {
                decoded.startsWith("[") -> {
                    val array = JSONArray(decoded)
                    if (array.length() == 0) throw IllegalStateException("пустая подписка")
                    array.getJSONObject(0)
                }
                decoded.startsWith("{") -> JSONObject(decoded)
                else -> invoke("convertShareLinksToXrayJson", JSONObject().put("text", decoded))
            }

            if (!config.has("outbounds")) throw IllegalStateException("в конфигурации нет outbounds")
            config.remove("inbounds")
            config.remove("inbound")
            config.remove("inboundDetour")

            val settings = JSONObject()
                .put("auth", "noauth")
                .put("udp", true)
            val sniffing = JSONObject()
                .put("enabled", true)
                .put("destOverride", JSONArray().put("http").put("tls").put("quic"))
            val inbound = JSONObject()
                .put("tag", "freektweak-in")
                .put("listen", "127.0.0.1")
                .put("port", port)
                .put("protocol", "socks")
                .put("settings", settings)
                .put("sniffing", sniffing)
            config.put("inbounds", JSONArray().put(inbound))
            if (!config.has("log")) config.put("log", JSONObject().put("loglevel", "warning"))
            return config.toString()
        }

        private fun xrayRunning(): Boolean {
            return try {
                val data = invoke("getXrayState", JSONObject())
                data.optBoolean("running", false)
            } catch (_: Throwable) {
                false
            }
        }

        @JvmStatic
        fun version(): String {
            return try {
                val data = invoke("xrayVersion", JSONObject())
                data.optString("version", "?")
            } catch (_: Throwable) {
                "недоступен"
            }
        }

        @Throws(Exception::class)
        private fun stopXray() {
            invoke("stopXray", JSONObject())
        }

        @Throws(Exception::class)
        private fun invoke(method: String, payload: JSONObject): JSONObject {
            val request = JSONObject()
                .put("apiVersion", API_VERSION)
                .put("method", method)
                .put("payload", payload)
            val response = JSONObject(LibXray.invoke(request.toString()))
            if (!response.optBoolean("success", false)) {
                throw IllegalStateException(response.optString("error", "Xray error"))
            }
            return response.optJSONObject("data") ?: JSONObject()
        }
    }
}
