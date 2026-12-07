package com.freektweak.winguard;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;

public final class TrafficLog {
    public static final class Event {
        public final long time = System.currentTimeMillis();
        public final String app;
        public final String proto;
        public final String target;
        public final String action;
        public final String detail;
        Event(String app, String proto, String target, String action, String detail) {
            this.app = app; this.proto = proto; this.target = target; this.action = action; this.detail = detail;
        }
        public String line() {
            String t = new SimpleDateFormat("HH:mm:ss", Locale.US).format(new Date(time));
            return t + "  " + action + "  " + app + "  " + proto + "  " + target + (detail.isEmpty()?"":" · "+detail);
        }
    }

    public interface Listener { void changed(); }
    private static final TrafficLog I = new TrafficLog();
    public static TrafficLog get() { return I; }

    private final ArrayList<Event> events = new ArrayList<>();
    private final CopyOnWriteArrayList<Listener> listeners = new CopyOnWriteArrayList<>();
    private final AtomicLong down = new AtomicLong();
    private final AtomicLong up = new AtomicLong();
    private final AtomicInteger active = new AtomicInteger();

    public synchronized void log(String app, String proto, String target, String action, String detail) {
        events.add(0, new Event(app, proto, target, action, detail == null ? "" : detail));
        if (events.size() > 350) events.remove(events.size() - 1);
        notifyChanged();
    }
    public synchronized List<Event> snapshot() { return new ArrayList<>(events); }
    public synchronized void clear() { events.clear(); notifyChanged(); }
    public void addDown(long n) { down.addAndGet(n); }
    public void addUp(long n) { up.addAndGet(n); }
    public long downBytes() { return down.get(); }
    public long upBytes() { return up.get(); }
    public int active() { return active.get(); }
    public void connectionOpen() { active.incrementAndGet(); notifyChanged(); }
    public void connectionClose() { active.decrementAndGet(); notifyChanged(); }
    public void addListener(Listener l) { listeners.addIfAbsent(l); }
    public void removeListener(Listener l) { listeners.remove(l); }
    private void notifyChanged() { for (Listener l : listeners) l.changed(); }

    public static String bytes(long v) {
        if (v < 1024) return v + " Б";
        if (v < 1024*1024) return String.format(Locale.US,"%.1f КБ",v/1024.0);
        if (v < 1024L*1024*1024) return String.format(Locale.US,"%.1f МБ",v/1048576.0);
        return String.format(Locale.US,"%.2f ГБ",v/1073741824.0);
    }
}
