package com.freektweak.mobile

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.graphics.drawable.Drawable
import android.net.TrafficStats
import android.os.Build

object AppInventory {
    class AppEntry(
        val label: String,
        val packageName: String,
        val uid: Int,
        val system: Boolean,
        val icon: Drawable?,
        val rx: Long,
        val tx: Long,
        val risk: Int,
        val dangerous: List<String>,
        /** dangerous permissions that are effectively GRANTED right now */
        val grantedDangerous: List<String> = emptyList(),
        /** installer package name, or "" when unknown */
        val installer: String = "",
        val firstInstall: Long = 0,
        val lastUpdate: Long = 0,
        /** every requested permission, full names — for exact checks */
        val requestedAll: List<String> = emptyList(),
    ) : Comparable<AppEntry> {

        override fun compareTo(other: AppEntry): Int = label.compareTo(other.label, ignoreCase = true)

        fun hasPermission(fullName: String) = requestedAll.contains(fullName)

        /** True when the apk did not come from a recognizable app store —
         *  the classic "левое" install: sideloaded via package installer,
         *  file manager, browser or unknown source. */
        fun isSideloaded(): Boolean {
            if (system) return false
            if (installer.isEmpty()) return true
            return when (installer) {
                "com.android.vending", // Google Play
                "com.google.android.feedback", // Play-delivered modules
                "com.amazon.venezia", // Amazon Appstore
                "com.huawei.appmarket", // AppGallery
                "com.xiaomi.mipicks", // GetApps
                "com.sec.android.app.samsungapps", // Galaxy Store
                "com.oppo.market",
                "com.vivo.appstore",
                -> false
                // com.android.packageinstaller и всё прочее — ручная установка
                else -> true
            }
        }

        /** Human-readable install source. */
        fun sourceLabel(): String {
            if (system) return "системное"
            if (!isSideloaded()) return "магазин"
            return "стороннее"
        }
    }

    fun internetApps(context: Context): List<AppEntry> {
        val pm = context.packageManager
        val packages = pm.getInstalledPackages(PackageManager.GET_PERMISSIONS)
        val unique = HashMap<Int, AppEntry>()
        for (pi in packages) {
            if (!requestsInternet(pi)) continue
            val ai = pi.applicationInfo ?: continue
            val label = pm.getApplicationLabel(ai).toString()
            val system = (ai.flags and ApplicationInfo.FLAG_SYSTEM) != 0
            val icon: Drawable? = try {
                pm.getApplicationIcon(ai)
            } catch (_: Exception) {
                null
            }
            var rx = TrafficStats.getUidRxBytes(ai.uid)
            var tx = TrafficStats.getUidTxBytes(ai.uid)
            if (rx < 0) rx = 0
            if (tx < 0) tx = 0
            val dangerous = dangerousPermissions(pi)
            val risk = riskScore(pi, dangerous)
            val granted = grantedDangerous(pm, pi)
            val installer = installerOf(pm, pi.packageName)
            val all: List<String> = pi.requestedPermissions?.toList() ?: emptyList()
            unique[ai.uid] = AppEntry(
                label, ai.packageName, ai.uid, system, icon, rx, tx, risk,
                dangerous, granted, installer, pi.firstInstallTime, pi.lastUpdateTime, all,
            )
        }
        return unique.values.sorted()
    }

    /** Installer package, API-correct across versions: null means the apk
     *  was placed outside any store flow (sideload/adb/preload). */
    private fun installerOf(pm: PackageManager, pkg: String): String {
        return try {
            if (Build.VERSION.SDK_INT >= 30) {
                val info = pm.getInstallSourceInfo(pkg)
                val installing = info.installingPackageName
                val initiating = info.initiatingPackageName
                installing ?: initiating ?: ""
            } else {
                @Suppress("DEPRECATION")
                pm.getInstallerPackageName(pkg) ?: ""
            }
        } catch (_: Throwable) {
            ""
        }
    }

    /** Dangerous permissions in their effective state: either runtime-granted
     *  or install-time granted (normal/legacy). Uses checkPermission which
     *  resolves both. */
    private fun grantedDangerous(pm: PackageManager, pi: PackageInfo): List<String> {
        val out = ArrayList<String>()
        val requested = pi.requestedPermissions ?: return out
        for (p in requested) {
            val dangerousName = p.contains("LOCATION") || p.contains("CAMERA") || p.contains("RECORD_AUDIO") ||
                p.contains("CONTACTS") || p.contains("SMS") || p.contains("CALL_LOG") ||
                p.contains("MICROPHONE") || p.contains("BODY_SENSORS") ||
                p.contains("READ_MEDIA") || p.contains("READ_EXTERNAL_STORAGE") ||
                p.contains("BLUETOOTH") || p.contains("NEARBY") ||
                "android.permission.SYSTEM_ALERT_WINDOW" == p
            if (!dangerousName) continue
            try {
                if (pm.checkPermission(p, pi.packageName) == PackageManager.PERMISSION_GRANTED) {
                    out.add(p.substring(p.lastIndexOf('.') + 1))
                }
            } catch (_: Throwable) {
            }
        }
        return out
    }

    private fun requestsInternet(pi: PackageInfo): Boolean {
        val requested = pi.requestedPermissions ?: return false
        return requested.any { it == "android.permission.INTERNET" }
    }

    private fun dangerousPermissions(pi: PackageInfo): List<String> {
        val out = ArrayList<String>()
        val requested = pi.requestedPermissions ?: return out
        for (p in requested) {
            if (p.contains("LOCATION") || p.contains("CAMERA") || p.contains("RECORD_AUDIO") ||
                p.contains("CONTACTS") || p.contains("SMS") || p.contains("CALL_LOG") ||
                p.contains("MICROPHONE") || p.contains("BODY_SENSORS") ||
                p.contains("READ_MEDIA") || p.contains("READ_EXTERNAL_STORAGE") ||
                p.contains("POST_NOTIFICATIONS") || p.contains("BLUETOOTH") ||
                p.contains("NEARBY")
            ) {
                out.add(p.substring(p.lastIndexOf('.') + 1))
            }
        }
        return out
    }

    private fun riskScore(pi: PackageInfo, dangerous: List<String>): Int {
        var score = dangerous.size * 10
        val requested = pi.requestedPermissions
        if (requested != null) {
            for (p in requested) {
                if ("android.permission.ACCESS_BACKGROUND_LOCATION" == p) score += 25
                if ("android.permission.SYSTEM_ALERT_WINDOW" == p) score += 25
                if ("android.permission.WRITE_SETTINGS" == p) score += 20
                if ("android.permission.REQUEST_INSTALL_PACKAGES" == p) score += 15
                if ("android.permission.READ_SMS" == p) score += 20
            }
        }
        return minOf(100, score)
    }
}
