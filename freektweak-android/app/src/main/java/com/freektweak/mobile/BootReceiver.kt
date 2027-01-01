package com.freektweak.mobile

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.VpnService

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (!RulesStore(context).startOnBoot()) return
        if (VpnService.prepare(context) != null) return
        context.startForegroundService(Intent(context, FirewallVpnService::class.java))
    }
}
