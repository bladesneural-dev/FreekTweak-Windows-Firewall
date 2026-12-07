package com.freektweak.winguard;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.net.VpnService;

public final class BootReceiver extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        if (!new RulesStore(context).startOnBoot()) return;
        if (VpnService.prepare(context) != null) return;
        context.startForegroundService(new Intent(context, FirewallVpnService.class));
    }
}
