package com.freektweak.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.location.Criteria
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.SystemClock
import android.util.Log

class LocationSpoofService : Service() {
    private val handler = Handler()
    private var locationManager: LocationManager? = null
    private var latitude = 55.7558
    private var longitude = 37.6173

    private val push = object : Runnable {
        override fun run() {
            if (!running) return
            pushLocations()
            handler.postDelayed(this, 2000)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent != null && ACTION_STOP == intent.action) {
            shutdown()
            stopSelf()
            return START_NOT_STICKY
        }
        if (intent != null) {
            latitude = intent.getDoubleExtra("lat", latitude)
            longitude = intent.getDoubleExtra("lon", longitude)
        }
        try {
            startNotification()
            setupProviders()
            running = true
            handler.removeCallbacks(push)
            handler.post(push)
            TrafficLog.log("FreekTweak", "GPS", "$latitude,$longitude", "OK", "mock location активен")
        } catch (t: Throwable) {
            Log.e(TAG, "start", t)
            TrafficLog.log("FreekTweak", "GPS", "", "ОШИБКА", t.message?.toString())
            shutdown()
            stopSelf()
        }
        return START_STICKY
    }

    private fun setupProviders() {
        locationManager = getSystemService(LocationManager::class.java)
        addProvider(LocationManager.GPS_PROVIDER)
        addProvider(LocationManager.NETWORK_PROVIDER)
    }

    private fun addProvider(provider: String) {
        val lm = locationManager ?: return
        try {
            lm.addTestProvider(
                provider, false, false, false, false,
                true, true, true, Criteria.POWER_LOW, Criteria.ACCURACY_FINE,
            )
        } catch (_: IllegalArgumentException) {
        }
        lm.setTestProviderEnabled(provider, true)
    }

    private fun pushLocations() {
        try {
            pushOne(LocationManager.GPS_PROVIDER)
            pushOne(LocationManager.NETWORK_PROVIDER)
        } catch (t: Throwable) {
            Log.e(TAG, "push", t)
            TrafficLog.log("FreekTweak", "GPS", "", "ОШИБКА", t.message?.toString())
            shutdown()
            stopSelf()
        }
    }

    private fun pushOne(provider: String) {
        val location = Location(provider)
        location.latitude = latitude
        location.longitude = longitude
        location.accuracy = 3.0f
        location.altitude = 0.0
        location.time = System.currentTimeMillis()
        if (Build.VERSION.SDK_INT >= 17) location.elapsedRealtimeNanos = SystemClock.elapsedRealtimeNanos()
        locationManager?.setTestProviderLocation(provider, location)
    }

    private fun startNotification() {
        val channelId = "location"
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(
                NotificationChannel(channelId, "FreekTweak Location", NotificationManager.IMPORTANCE_LOW),
            )
        }
        val pi = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(this, channelId)
            .setContentTitle("FreekTweak GPS spoof")
            .setContentText("Mock location: $latitude, $longitude")
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(43, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION)
        } else {
            startForeground(43, notification)
        }
    }

    private fun shutdown() {
        running = false
        handler.removeCallbacks(push)
        locationManager?.let { lm ->
            try {
                lm.removeTestProvider(LocationManager.GPS_PROVIDER)
            } catch (_: Throwable) {
            }
            try {
                lm.removeTestProvider(LocationManager.NETWORK_PROVIDER)
            } catch (_: Throwable) {
            }
        }
        stopForeground(true)
    }

    override fun onDestroy() {
        shutdown()
        super.onDestroy()
    }

    override fun onBind(intent: Intent): IBinder? = null

    companion object {
        const val ACTION_START = "com.freektweak.mobile.LOCATION_START"
        const val ACTION_STOP = "com.freektweak.mobile.LOCATION_STOP"
        private const val TAG = "LocationSpoof"

        @Volatile
        private var running = false

        @JvmStatic
        fun isRunning() = running
    }
}
