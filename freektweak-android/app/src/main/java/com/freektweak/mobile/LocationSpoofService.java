package com.freektweak.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.location.Criteria;
import android.location.Location;
import android.location.LocationManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.SystemClock;
import android.util.Log;

public final class LocationSpoofService extends Service {
    public static final String ACTION_START = "com.freektweak.mobile.LOCATION_START";
    public static final String ACTION_STOP = "com.freektweak.mobile.LOCATION_STOP";
    private static final String TAG = "LocationSpoof";
    private static volatile boolean running = false;

    private final Handler handler = new Handler();
    private LocationManager locationManager;
    private double latitude = 55.7558;
    private double longitude = 37.6173;

    private final Runnable push = new Runnable() {
        @Override public void run() {
            if (!running) return;
            pushLocations();
            handler.postDelayed(this, 2000);
        }
    };

    public static boolean isRunning() { return running; }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            shutdown();
            stopSelf();
            return START_NOT_STICKY;
        }
        if (intent != null) {
            latitude = intent.getDoubleExtra("lat", latitude);
            longitude = intent.getDoubleExtra("lon", longitude);
        }
        try {
            startNotification();
            setupProviders();
            running = true;
            handler.removeCallbacks(push);
            handler.post(push);
            TrafficLog.get().log("FreekTweak", "GPS", latitude + "," + longitude, "OK", "mock location активен");
        } catch (Throwable t) {
            Log.e(TAG, "start", t);
            TrafficLog.get().log("FreekTweak", "GPS", "", "ОШИБКА", String.valueOf(t.getMessage()));
            shutdown();
            stopSelf();
        }
        return START_STICKY;
    }

    private void setupProviders() {
        locationManager = getSystemService(LocationManager.class);
        addProvider(LocationManager.GPS_PROVIDER);
        addProvider(LocationManager.NETWORK_PROVIDER);
    }

    private void addProvider(String provider) {
        try {
            locationManager.addTestProvider(provider, false, false, false, false,
                    true, true, true, Criteria.POWER_LOW, Criteria.ACCURACY_FINE);
        } catch (IllegalArgumentException ignored) {}
        locationManager.setTestProviderEnabled(provider, true);
    }

    private void pushLocations() {
        try {
            pushOne(LocationManager.GPS_PROVIDER);
            pushOne(LocationManager.NETWORK_PROVIDER);
        } catch (Throwable t) {
            Log.e(TAG, "push", t);
            TrafficLog.get().log("FreekTweak", "GPS", "", "ОШИБКА", String.valueOf(t.getMessage()));
            shutdown();
            stopSelf();
        }
    }

    private void pushOne(String provider) {
        Location location = new Location(provider);
        location.setLatitude(latitude);
        location.setLongitude(longitude);
        location.setAccuracy(3.0f);
        location.setAltitude(0);
        location.setTime(System.currentTimeMillis());
        if (Build.VERSION.SDK_INT >= 17) location.setElapsedRealtimeNanos(SystemClock.elapsedRealtimeNanos());
        locationManager.setTestProviderLocation(provider, location);
    }

    private void startNotification() {
        String channelId = "location";
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(new NotificationChannel(channelId, "FreekTweak Location", NotificationManager.IMPORTANCE_LOW));
        }
        PendingIntent pi = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class),
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification notification = new Notification.Builder(this, channelId)
                .setContentTitle("FreekTweak GPS spoof")
                .setContentText("Mock location: " + latitude + ", " + longitude)
                .setSmallIcon(R.mipmap.ic_launcher)
                .setContentIntent(pi)
                .setOngoing(true)
                .build();
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(43, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION);
        } else {
            startForeground(43, notification);
        }
    }

    private void shutdown() {
        running = false;
        handler.removeCallbacks(push);
        if (locationManager != null) {
            try { locationManager.removeTestProvider(LocationManager.GPS_PROVIDER); } catch (Throwable ignored) {}
            try { locationManager.removeTestProvider(LocationManager.NETWORK_PROVIDER); } catch (Throwable ignored) {}
        }
        stopForeground(true);
    }

    @Override public void onDestroy() { shutdown(); super.onDestroy(); }
    @Override public IBinder onBind(Intent intent) { return null; }
}
