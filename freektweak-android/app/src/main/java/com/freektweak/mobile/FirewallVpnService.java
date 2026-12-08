package com.freektweak.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.VpnService;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.util.Log;

import java.io.File;
import java.io.FileOutputStream;
import java.net.DatagramSocket;
import java.net.Socket;

import hev.htproxy.TProxyService;

public final class FirewallVpnService extends VpnService
        implements SocksRelayServer.Protector, SocksRelayServer.NetworkState {
    private static final String TAG = "FreekTweakVPN";
    private static final int NOTIFICATION_ID = 42;
    public static final String ACTION_STOP = "com.freektweak.mobile.STOP";
    private static volatile boolean running = false;

    private ParcelFileDescriptor tun;
    private SocksRelayServer relay;

    public static boolean isRunning() { return running; }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            shutdown();
            stopSelf();
            return START_NOT_STICKY;
        }
        startFirewall();
        return START_STICKY;
    }

    private void startFirewall() {
        if (running) return;
        try {
            startForegroundNotification();
            XrayManager xray = XrayManager.get(this);
            if (xray.enabled()) xray.start(this::protect);
            relay = new SocksRelayServer(this, this, this);
            int port = relay.start();

            Builder builder = new Builder()
                    .setSession("FreekTweak")
                    .setMtu(8500)
                    .addAddress("198.18.0.1", 32)
                    .addAddress("fc00::1", 128)
                    .addDnsServer("198.18.0.2")
                    .addRoute("0.0.0.0", 0)
                    .addRoute("::", 0)
                    .setBlocking(true);
            try { builder.addDisallowedApplication(getPackageName()); } catch (Exception ignored) {}
            tun = builder.establish();
            if (tun == null) throw new IllegalStateException("VpnService.establish вернул null");

            File config = new File(getFilesDir(), "hev-socks5-tunnel.yml");
            writeConfig(config, port);
            if (!TProxyService.TProxyStartService(config.getAbsolutePath(), tun.getFd())) {
                throw new IllegalStateException("не удалось запустить tun2socks");
            }

            running = true;
            TrafficLog.get().log("FreekTweak", "VPN", "0.0.0.0/0", "OK", "защита активна");
        } catch (Exception e) {
            Log.e(TAG, "start", e);
            TrafficLog.get().log("FreekTweak", "VPN", "", "ОШИБКА", String.valueOf(e.getMessage()));
            shutdown();
        }
    }

    private void writeConfig(File file, int port) throws Exception {
        String user = relay.user();
        String pass = relay.password();
        String yaml =
                "tunnel:\n" +
                "  mtu: 8500\n" +
                "  ipv4: 198.18.0.1\n" +
                "  ipv6: 'fc00::1'\n" +
                "  icmp: 'off'\n" +
                "socks5:\n" +
                "  port: " + port + "\n" +
                "  address: 127.0.0.1\n" +
                "  udp: 'tcp'\n" +
                "  username: '" + user + "'\n" +
                "  password: '" + pass + "'\n" +
                "mapdns:\n" +
                "  address: 198.18.0.2\n" +
                "  port: 53\n" +
                "  network: 100.64.0.0\n" +
                "  netmask: 255.192.0.0\n" +
                "  cache-size: 10000\n" +
                "misc:\n" +
                "  task-stack-size: 86016\n" +
                "  tcp-buffer-size: 65536\n" +
                "  udp-recv-buffer-size: 524288\n" +
                "  udp-copy-buffer-nums: 10\n" +
                "  max-session-count: 768\n" +
                "  connect-timeout: 10000\n" +
                "  tcp-read-write-timeout: 300000\n" +
                "  udp-read-write-timeout: 60000\n" +
                "  log-level: warn\n";
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(yaml.getBytes("UTF-8"));
        }
    }

    private void startForegroundNotification() {
        String channelId = "vpn";
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(new NotificationChannel(channelId, "FreekTweak VPN", NotificationManager.IMPORTANCE_LOW));
        }
        Intent open = new Intent(this, MainActivity.class);
        PendingIntent pi = PendingIntent.getActivity(this, 0, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification notification = new Notification.Builder(this, channelId)
                .setContentTitle("FreekTweak активен")
                .setContentText("Локальный файрвол и фильтрация трекеров")
                .setSmallIcon(R.mipmap.ic_launcher)
                .setContentIntent(pi)
                .setOngoing(true)
                .build();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        } else {
            startForeground(NOTIFICATION_ID, notification);
        }
    }

    private void shutdown() {
        running = false;
        try { TProxyService.TProxyStopService(); } catch (Throwable ignored) {}
        try { XrayManager.get(this).stop(); } catch (Throwable ignored) {}
        if (relay != null) relay.stop();
        if (tun != null) {
            try { tun.close(); } catch (Exception ignored) {}
            tun = null;
        }
        stopForeground(true);
    }

    @Override public void onDestroy() { shutdown(); super.onDestroy(); }
    @Override public void onRevoke() { shutdown(); super.onRevoke(); }


    @Override
    public boolean wifi() {
        NetworkCapabilities c = capabilities();
        return c != null && c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI);
    }

    @Override
    public boolean mobile() {
        NetworkCapabilities c = capabilities();
        return c != null && c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR);
    }

    private NetworkCapabilities capabilities() {
        ConnectivityManager cm = getSystemService(ConnectivityManager.class);
        Network active = cm.getActiveNetwork();
        NetworkCapabilities activeCaps = active == null ? null : cm.getNetworkCapabilities(active);
        if (activeCaps != null && !activeCaps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return activeCaps;
        for (Network network : cm.getAllNetworks()) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(network);
            if (caps != null && !caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
                    && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return caps;
        }
        return activeCaps;
    }
}
