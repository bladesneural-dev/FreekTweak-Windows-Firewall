package com.freektweak.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import hev.htproxy.TProxyService
import java.io.File
import java.io.FileOutputStream

class FirewallVpnService : VpnService(), SocksRelayServer.Protector, SocksRelayServer.NetworkState {
    private var tun: ParcelFileDescriptor? = null
    private var relay: SocksRelayServer? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent != null && ACTION_STOP == intent.action) {
            shutdown()
            stopSelf()
            return START_NOT_STICKY
        }
        startFirewall()
        return START_STICKY
    }

    private fun startFirewall() {
        if (running) return
        try {
            startForegroundNotification()
            val xray = XrayManager.get(this)
            if (xray.enabled()) xray.start(XrayManager.FdProtector { fd -> protect(fd) })
            val server = SocksRelayServer(this, this, this)
            relay = server
            val port = server.start()

            val builder = Builder()
                .setSession("FreekTweak")
                .setMtu(8500)
                .addAddress("198.18.0.1", 32)
                .addAddress("fc00::1", 128)
                .addDnsServer("198.18.0.2")
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0)
                .setBlocking(true)
            try {
                builder.addDisallowedApplication(packageName)
            } catch (_: Exception) {
            }
            val established = builder.establish()
                ?: throw IllegalStateException("VpnService.establish вернул null")
            tun = established

            val config = File(filesDir, "hev-socks5-tunnel.yml")
            writeConfig(config, port)
            if (!TProxyService.TProxyStartService(config.absolutePath, established.fd)) {
                throw IllegalStateException("не удалось запустить tun2socks")
            }

            running = true
            TrafficLog.log("FreekTweak", "VPN", "0.0.0.0/0", "OK", "защита активна")
        } catch (e: Exception) {
            Log.e(TAG, "start", e)
            TrafficLog.log("FreekTweak", "VPN", "", "ОШИБКА", e.message?.toString())
            shutdown()
        }
    }

    private fun writeConfig(file: File, port: Int) {
        val server = relay ?: throw IllegalStateException("relay not started")
        val user = server.user()
        val pass = server.password()
        val yaml = """
            tunnel:
              mtu: 8500
              ipv4: 198.18.0.1
              ipv6: 'fc00::1'
              icmp: 'off'
            socks5:
              port: $port
              address: 127.0.0.1
              udp: 'tcp'
              username: '$user'
              password: '$pass'
            mapdns:
              address: 198.18.0.2
              port: 53
              network: 100.64.0.0
              netmask: 255.192.0.0
              cache-size: 10000
            misc:
              task-stack-size: 86016
              tcp-buffer-size: 65536
              udp-recv-buffer-size: 524288
              udp-copy-buffer-nums: 10
              max-session-count: 768
              connect-timeout: 10000
              tcp-read-write-timeout: 300000
              udp-read-write-timeout: 60000
              log-level: warn
        """.trimIndent() + "\n"
        FileOutputStream(file).use { out ->
            out.write(yaml.toByteArray(Charsets.UTF_8))
        }
    }

    private fun startForegroundNotification() {
        val channelId = "vpn"
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(
                NotificationChannel(channelId, "FreekTweak VPN", NotificationManager.IMPORTANCE_LOW),
            )
        }
        val open = Intent(this, MainActivity::class.java)
        val pi = PendingIntent.getActivity(
            this, 0, open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(this, channelId)
            .setContentTitle("FreekTweak активен")
            .setContentText("Локальный файрвол и фильтрация трекеров")
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun shutdown() {
        running = false
        try {
            TProxyService.TProxyStopService()
        } catch (_: Throwable) {
        }
        try {
            XrayManager.get(this).stop()
        } catch (_: Throwable) {
        }
        relay?.stop()
        tun?.let {
            try {
                it.close()
            } catch (_: Exception) {
            }
            tun = null
        }
        stopForeground(true)
    }

    override fun onDestroy() {
        shutdown()
        super.onDestroy()
    }

    override fun onRevoke() {
        shutdown()
        super.onRevoke()
    }

    override fun wifi(): Boolean {
        val c = capabilities()
        return c != null && c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
    }

    override fun mobile(): Boolean {
        val c = capabilities()
        return c != null && c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
    }

    private fun capabilities(): NetworkCapabilities? {
        val cm = getSystemService(ConnectivityManager::class.java)
        val active = cm.activeNetwork
        val activeCaps = if (active == null) null else cm.getNetworkCapabilities(active)
        if (activeCaps != null && !activeCaps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return activeCaps
        for (network in cm.allNetworks) {
            val caps = cm.getNetworkCapabilities(network)
            if (caps != null && !caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
                caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            ) {
                return caps
            }
        }
        return activeCaps
    }

    companion object {
        private const val TAG = "FreekTweakVPN"
        private const val NOTIFICATION_ID = 42
        const val ACTION_STOP = "com.freektweak.mobile.STOP"

        @Volatile
        private var running = false

        @JvmStatic
        fun isRunning() = running
    }
}
