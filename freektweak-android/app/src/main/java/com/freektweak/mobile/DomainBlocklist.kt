package com.freektweak.mobile

import android.content.Context
import java.io.BufferedReader
import java.io.InputStreamReader
import java.util.Locale

object DomainBlocklist {
    private val mobile = HashSet<String>()
    private val ads = HashSet<String>()
    private val trackers = HashSet<String>()
    private var loaded = false

    @Synchronized
    fun init(c: Context) {
        if (loaded) return
        loaded = true
        val app = c.applicationContext
        load(app, "mobile_telemetry.txt", mobile)
        load(app, "ads.txt", ads)
        load(app, "trackers.txt", trackers)
    }

    private fun load(c: Context, file: String, out: HashSet<String>) {
        try {
            BufferedReader(InputStreamReader(c.assets.open("blocklists/$file"))).use { r ->
                r.forEachLine { line ->
                    val s = line.trim().lowercase(Locale.ROOT)
                    if (s.isNotEmpty() && !s.startsWith("#")) out.add(s)
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun matches(set: HashSet<String>, host: String?): Boolean {
        var h = host?.lowercase(Locale.ROOT) ?: return false
        if (h.endsWith(".")) h = h.substring(0, h.length - 1)
        while (h.isNotEmpty()) {
            if (set.contains(h)) return true
            val dot = h.indexOf('.')
            if (dot < 0) break
            h = h.substring(dot + 1)
        }
        return false
    }

    fun blockedCategory(host: String?, r: RulesStore): String? {
        if (r.blockMobileTelemetry() && matches(mobile, host)) return "мобильная телеметрия"
        if (r.blockAds() && matches(ads, host)) return "реклама"
        if (r.blockTrackers() && matches(trackers, host)) return "трекер"
        return null
    }
}
