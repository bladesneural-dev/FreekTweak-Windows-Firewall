package com.freektweak.winguard;

import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.graphics.drawable.Drawable;
import android.net.TrafficStats;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;

public final class AppInventory {
    public static final class AppEntry implements Comparable<AppEntry> {
        public final String label;
        public final String packageName;
        public final int uid;
        public final boolean system;
        public final Drawable icon;
        public final long rx;
        public final long tx;
        public final int risk;
        public final List<String> dangerous;

        AppEntry(String label, String packageName, int uid, boolean system, Drawable icon,
                 long rx, long tx, int risk, List<String> dangerous) {
            this.label = label; this.packageName = packageName; this.uid = uid; this.system = system;
            this.icon = icon; this.rx = rx; this.tx = tx; this.risk = risk; this.dangerous = dangerous;
        }
        @Override public int compareTo(AppEntry o) { return label.compareToIgnoreCase(o.label); }
    }

    public static List<AppEntry> internetApps(Context context) {
        PackageManager pm = context.getPackageManager();
        List<PackageInfo> packages = pm.getInstalledPackages(PackageManager.GET_PERMISSIONS);
        HashMap<Integer, AppEntry> unique = new HashMap<>();
        for (PackageInfo pi : packages) {
            if (!requestsInternet(pi)) continue;
            ApplicationInfo ai = pi.applicationInfo;
            String label = pm.getApplicationLabel(ai).toString();
            boolean system = (ai.flags & ApplicationInfo.FLAG_SYSTEM) != 0;
            Drawable icon;
            try { icon = pm.getApplicationIcon(ai); } catch (Exception e) { icon = null; }
            long rx = TrafficStats.getUidRxBytes(ai.uid);
            long tx = TrafficStats.getUidTxBytes(ai.uid);
            if (rx < 0) rx = 0;
            if (tx < 0) tx = 0;
            List<String> dangerous = dangerousPermissions(pi);
            int risk = riskScore(pi, dangerous);
            unique.put(ai.uid, new AppEntry(label, ai.packageName, ai.uid, system, icon, rx, tx, risk, dangerous));
        }
        ArrayList<AppEntry> result = new ArrayList<>(unique.values());
        Collections.sort(result);
        return result;
    }

    private static boolean requestsInternet(PackageInfo pi) {
        if (pi.requestedPermissions == null) return false;
        for (String p : pi.requestedPermissions) if ("android.permission.INTERNET".equals(p)) return true;
        return false;
    }

    private static List<String> dangerousPermissions(PackageInfo pi) {
        ArrayList<String> out = new ArrayList<>();
        if (pi.requestedPermissions == null) return out;
        for (String p : pi.requestedPermissions) {
            if (p.contains("LOCATION") || p.contains("CAMERA") || p.contains("RECORD_AUDIO")
                    || p.contains("CONTACTS") || p.contains("SMS") || p.contains("CALL_LOG")
                    || p.contains("MICROPHONE") || p.contains("BODY_SENSORS")
                    || p.contains("READ_MEDIA") || p.contains("READ_EXTERNAL_STORAGE")
                    || p.contains("POST_NOTIFICATIONS") || p.contains("BLUETOOTH")
                    || p.contains("NEARBY")) out.add(p.substring(p.lastIndexOf('.') + 1));
        }
        return out;
    }

    private static int riskScore(PackageInfo pi, List<String> dangerous) {
        int score = dangerous.size() * 10;
        if (pi.requestedPermissions != null) {
            for (String p : pi.requestedPermissions) {
                if ("android.permission.ACCESS_BACKGROUND_LOCATION".equals(p)) score += 25;
                if ("android.permission.SYSTEM_ALERT_WINDOW".equals(p)) score += 25;
                if ("android.permission.WRITE_SETTINGS".equals(p)) score += 20;
                if ("android.permission.REQUEST_INSTALL_PACKAGES".equals(p)) score += 15;
                if ("android.permission.READ_SMS".equals(p)) score += 20;
            }
        }
        return Math.min(100, score);
    }
}
