package com.freektweak.winguard;

import android.content.Context;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.util.HashSet;
import java.util.Locale;

public final class DomainBlocklist {
    private static DomainBlocklist instance;
    private final HashSet<String> mobile = new HashSet<>();
    private final HashSet<String> ads = new HashSet<>();
    private final HashSet<String> trackers = new HashSet<>();

    private DomainBlocklist(Context c) {
        load(c, "mobile_telemetry.txt", mobile);
        load(c, "ads.txt", ads);
        load(c, "trackers.txt", trackers);
    }
    public static synchronized DomainBlocklist get(Context c) {
        if (instance == null) instance = new DomainBlocklist(c.getApplicationContext());
        return instance;
    }
    private void load(Context c, String file, HashSet<String> out) {
        try (BufferedReader r = new BufferedReader(new InputStreamReader(c.getAssets().open("blocklists/" + file)))) {
            String s;
            while ((s = r.readLine()) != null) {
                s = s.trim().toLowerCase(Locale.ROOT);
                if (!s.isEmpty() && !s.startsWith("#")) out.add(s);
            }
        } catch (Exception ignored) {}
    }
    private static boolean matches(HashSet<String> set, String host) {
        if (host == null) return false;
        host = host.toLowerCase(Locale.ROOT);
        if (host.endsWith(".")) host = host.substring(0, host.length() - 1);
        while (!host.isEmpty()) {
            if (set.contains(host)) return true;
            int dot = host.indexOf('.');
            if (dot < 0) break;
            host = host.substring(dot + 1);
        }
        return false;
    }
    public String blockedCategory(String host, RulesStore r) {
        if (r.blockMobileTelemetry() && matches(mobile, host)) return "мобильная телеметрия";
        if (r.blockAds() && matches(ads, host)) return "реклама";
        if (r.blockTrackers() && matches(trackers, host)) return "трекер";
        return null;
    }
}
