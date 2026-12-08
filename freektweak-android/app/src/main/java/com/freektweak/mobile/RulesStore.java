package com.freektweak.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;

public final class RulesStore {
    public static final String MODE_NEVER = "never";
    public static final String MODE_ALWAYS = "always";
    public static final String MODE_WIFI = "wifi";
    public static final String MODE_MOBILE = "mobile";
    public static final String ROUTE_AUTO = "auto";
    public static final String ROUTE_DIRECT = "direct";
    public static final String ROUTE_XRAY = "xray";
    private final SharedPreferences p;
    private final PackageManager pm;
    private final String ownPackage;

    public RulesStore(Context c) {
        p = c.getSharedPreferences("freektweak_rules", Context.MODE_PRIVATE);
        pm = c.getPackageManager();
        ownPackage = c.getPackageName();
    }

    public String modeForUid(int uid) { return p.getString("rule_" + uid, MODE_NEVER); }
    public void setModeForUid(int uid, String mode) { p.edit().putString("rule_" + uid, mode).apply(); }
    public String routeForUid(int uid) { return p.getString("route_" + uid, ROUTE_AUTO); }
    public void setRouteForUid(int uid, String route) { p.edit().putString("route_" + uid, route).apply(); }
    public static String routeTitle(String r) {
        return ROUTE_DIRECT.equals(r) ? "Direct" : ROUTE_XRAY.equals(r) ? "Xray" : "Авто";
    }
    public boolean lockdown() { return p.getBoolean("lockdown", false); }
    public void setLockdown(boolean v) { p.edit().putBoolean("lockdown", v).apply(); }
    public boolean blockUnknownUid() { return p.getBoolean("block_unknown_uid", true); }
    public void setBlockUnknownUid(boolean v) { p.edit().putBoolean("block_unknown_uid", v).apply(); }
    public boolean blockMobileTelemetry() { return p.getBoolean("bl_mobile", true); }
    public boolean blockAds() { return p.getBoolean("bl_ads", true); }
    public boolean blockTrackers() { return p.getBoolean("bl_trackers", true); }
    public void setCategory(String key, boolean v) { p.edit().putBoolean(key, v).apply(); }
    public boolean category(String key) { return p.getBoolean(key, true); }
    public boolean startOnBoot() { return p.getBoolean("start_on_boot", false); }
    public void setStartOnBoot(boolean v) { p.edit().putBoolean("start_on_boot", v).apply(); }
    public boolean notifications() { return p.getBoolean("notifications", true); }
    public void setNotifications(boolean v) { p.edit().putBoolean("notifications", v).apply(); }

    public boolean isCriticalUid(int uid) {
        if (uid >= 0 && uid < 10000) return true;
        String name = pm.getNameForUid(uid);
        return ownPackage.equals(name) || (name != null && name.startsWith("android"));
    }

    public boolean isBlocked(int uid, boolean wifi, boolean mobile) {
        if (isCriticalUid(uid)) return false;
        if (lockdown()) return true;
        String mode = modeForUid(uid);
        if (MODE_ALWAYS.equals(mode)) return true;
        if (MODE_WIFI.equals(mode) && wifi) return true;
        return MODE_MOBILE.equals(mode) && mobile;
    }

    public static String modeTitle(String mode) {
        if (MODE_ALWAYS.equals(mode)) return "Везде";
        if (MODE_WIFI.equals(mode)) return "Wi-Fi";
        if (MODE_MOBILE.equals(mode)) return "LTE";
        return "Разрешено";
    }
}
