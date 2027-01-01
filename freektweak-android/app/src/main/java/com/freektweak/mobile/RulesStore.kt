package com.freektweak.mobile

import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager

class RulesStore(c: Context) {
    companion object {
        const val MODE_NEVER = "never"
        const val MODE_ALWAYS = "always"
        const val MODE_WIFI = "wifi"
        const val MODE_MOBILE = "mobile"
        const val ROUTE_AUTO = "auto"
        const val ROUTE_DIRECT = "direct"
        const val ROUTE_XRAY = "xray"

        fun routeTitle(r: String?): String =
            if (ROUTE_DIRECT == r) "Direct" else if (ROUTE_XRAY == r) "Xray" else "Авто"

        fun modeTitle(mode: String?): String {
            if (MODE_ALWAYS == mode) return "Везде"
            if (MODE_WIFI == mode) return "Wi-Fi"
            if (MODE_MOBILE == mode) return "LTE"
            return "Разрешено"
        }
    }

    private val p: SharedPreferences = c.getSharedPreferences("freektweak_rules", Context.MODE_PRIVATE)
    private val pm: PackageManager = c.packageManager
    private val ownPackage: String = c.packageName

    fun modeForUid(uid: Int): String = p.getString("rule_$uid", MODE_NEVER) ?: MODE_NEVER
    fun setModeForUid(uid: Int, mode: String) = p.edit().putString("rule_$uid", mode).apply()
    fun routeForUid(uid: Int): String = p.getString("route_$uid", ROUTE_AUTO) ?: ROUTE_AUTO
    fun setRouteForUid(uid: Int, route: String) = p.edit().putString("route_$uid", route).apply()
    fun lockdown() = p.getBoolean("lockdown", false)
    fun setLockdown(v: Boolean) = p.edit().putBoolean("lockdown", v).apply()
    fun blockUnknownUid() = p.getBoolean("block_unknown_uid", true)
    fun setBlockUnknownUid(v: Boolean) = p.edit().putBoolean("block_unknown_uid", v).apply()
    fun blockMobileTelemetry() = p.getBoolean("bl_mobile", true)
    fun blockAds() = p.getBoolean("bl_ads", true)
    fun blockTrackers() = p.getBoolean("bl_trackers", true)
    fun setCategory(key: String, v: Boolean) = p.edit().putBoolean(key, v).apply()
    fun category(key: String) = p.getBoolean(key, true)
    fun startOnBoot() = p.getBoolean("start_on_boot", false)
    fun setStartOnBoot(v: Boolean) = p.edit().putBoolean("start_on_boot", v).apply()
    fun notifications() = p.getBoolean("notifications", true)
    fun setNotifications(v: Boolean) = p.edit().putBoolean("notifications", v).apply()

    fun isCriticalUid(uid: Int): Boolean {
        if (uid >= 0 && uid < 10000) return true
        val name = pm.getNameForUid(uid)
        return ownPackage == name || (name != null && name.startsWith("android"))
    }

    fun isBlocked(uid: Int, wifi: Boolean, mobile: Boolean): Boolean {
        if (isCriticalUid(uid)) return false
        if (lockdown()) return true
        val mode = modeForUid(uid)
        if (MODE_ALWAYS == mode) return true
        if (MODE_WIFI == mode && wifi) return true
        return MODE_MOBILE == mode && mobile
    }
}
