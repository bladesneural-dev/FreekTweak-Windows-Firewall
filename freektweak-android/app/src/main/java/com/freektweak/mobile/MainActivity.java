package com.freektweak.mobile;

import android.app.Activity;
import android.app.AppOpsManager;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.Uri;
import android.net.VpnService;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.provider.Settings;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

public final class MainActivity extends Activity {
    private static final int REQ_VPN = 10;
    private static final int BG = Color.rgb(7, 11, 18);
    private static final int CARD = Color.rgb(15, 23, 36);
    private static final int CYAN = Color.rgb(34, 211, 238);
    private static final int GREEN = Color.rgb(65, 224, 160);
    private static final int RED = Color.rgb(248, 113, 113);
    private static final int TEXT = Color.rgb(226, 232, 240);
    private static final int MUTED = Color.rgb(148, 163, 184);

    private final Handler handler = new Handler();
    private LinearLayout root;
    private FrameLayout content;
    private TextView status;
    private RulesStore rules;
    private List<AppInventory.AppEntry> apps = new ArrayList<>();
    private int tab = 0;
    private final Runnable ticker = new Runnable() {
        @Override public void run() {
            updateStatus();
            if (tab == 0) showNetwork();
            handler.postDelayed(this, 1500);
        }
    };

    @Override protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        rules = new RulesStore(this);
        buildShell();
        showTab(0);
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 3);
        }
    }

    @Override protected void onResume() {
        super.onResume();
        updateStatus();
        handler.post(ticker);
    }

    @Override protected void onPause() {
        handler.removeCallbacks(ticker);
        super.onPause();
    }

    private void buildShell() {
        root = column();
        root.setBackgroundColor(BG);

        LinearLayout top = column();
        top.setPadding(dp(18), dp(14), dp(18), dp(10));
        TextView title = text("FreekTweak", 24, TEXT, true);
        status = text("Проверка…", 13, MUTED, false);
        top.addView(title);
        top.addView(status);

        LinearLayout actions = row();
        Button start = button("Запустить защиту");
        Button stop = button("Стоп");
        start.setOnClickListener(v -> startVpn());
        stop.setOnClickListener(v -> startService(new Intent(this, FirewallVpnService.class).setAction(FirewallVpnService.ACTION_STOP)));
        actions.addView(start, hweight(1));
        actions.addView(stop, hweight(1));
        top.addView(actions);

        LinearLayout tabs = row();
        String[] names = {"Сеть", "Файрвол", "DNS", "Приватность", "Настройки"};
        for (int i = 0; i < names.length; i++) {
            final int index = i;
            Button b = button(names[i]);
            b.setTextSize(12);
            b.setOnClickListener(v -> showTab(index));
            tabs.addView(b, hweight(1));
        }
        top.addView(tabs);

        content = new FrameLayout(this);
        root.addView(top, new LinearLayout.LayoutParams(-1, -2));
        root.addView(content, vweight(1));
        setContentView(root);
    }

    private void updateStatus() {
        boolean on = FirewallVpnService.isRunning();
        status.setText(on ? "Защита активна · ↓ " + TrafficLog.bytes(TrafficLog.get().downBytes())
                + " · ↑ " + TrafficLog.bytes(TrafficLog.get().upBytes())
                + " · потоков " + TrafficLog.get().active() : "Защита остановлена");
        status.setTextColor(on ? GREEN : MUTED);
    }

    private void startVpn() {
        Intent permission = VpnService.prepare(this);
        if (permission != null) startActivityForResult(permission, REQ_VPN);
        else startForegroundService(new Intent(this, FirewallVpnService.class));
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode == REQ_VPN && resultCode == RESULT_OK) {
            startForegroundService(new Intent(this, FirewallVpnService.class));
        }
        super.onActivityResult(requestCode, resultCode, data);
    }

    private void showTab(int index) {
        tab = index;
        if (index == 0) showNetwork();
        else if (index == 1) showFirewall();
        else if (index == 2) showDns();
        else if (index == 3) showPrivacy();
        else showSettings();
    }

    private void showNetwork() {
        LinearLayout page = page();
        page.addView(card("Трафик", "↓ " + TrafficLog.bytes(TrafficLog.get().downBytes())
                + "   ↑ " + TrafficLog.bytes(TrafficLog.get().upBytes())
                + "\nАктивных потоков: " + TrafficLog.get().active()
                + "\nDNS-карта: 100.64.0.0/10 · IPv4+IPv6 · UDP-over-TCP"));
        TextView eventsTitle = text("Живые события", 18, TEXT, true);
        eventsTitle.setPadding(0, dp(14), 0, dp(6));
        page.addView(eventsTitle);
        List<TrafficLog.Event> events = TrafficLog.get().snapshot();
        if (events.isEmpty()) page.addView(card("Пока пусто", "Запустите защиту — соединения приложений появятся здесь."));
        int count = 0;
        for (TrafficLog.Event e : events) {
            if (++count > 30) break;
            int color = e.line().contains("БЛОК") ? RED : (e.line().contains("ОШИБКА") ? RED : GREEN);
            page.addView(eventCard(e.line(), color));
        }
        setPage(page);
    }

    private void showFirewall() {
        LinearLayout page = page();
        page.addView(card("Файрвол приложений", "Кнопка режима переключает: Разрешено → Везде → Wi-Fi → LTE. Правила применяются к новым соединениям без перезапуска VPN."));
        ListView list = new ListView(this);
        list.setDivider(null);
        list.setDividerHeight(dp(8));
        page.addView(list, vweight(1));
        setDirectPage(page);
        new Thread(() -> {
            List<AppInventory.AppEntry> loaded = AppInventory.internetApps(this);
            handler.post(() -> {
                apps = loaded;
                list.setAdapter(new AppAdapter(apps, false));
            });
        }, "apps-load").start();
    }

    private void showDns() {
        LinearLayout page = page();
        page.addView(card("DNS и доменные фильтры", "Системные DNS-запросы переводятся в mapped-DNS, поэтому фильтр видит реальные домены даже при подключениях по IP. Приложения с собственным DoH могут обходить DNS-фильтрацию — это ограничение Android без root."));
        page.addView(switchRow("Мобильная телеметрия", rules.category("bl_mobile"), v -> {
            rules.setCategory("bl_mobile", ((Switch) v).isChecked());
        }));
        page.addView(switchRow("Рекламные домены", rules.category("bl_ads"), v -> {
            rules.setCategory("bl_ads", ((Switch) v).isChecked());
        }));
        page.addView(switchRow("Трекеры", rules.category("bl_trackers"), v -> {
            rules.setCategory("bl_trackers", ((Switch) v).isChecked());
        }));
        page.addView(switchRow("Блокировать неопознанные UID", rules.blockUnknownUid(), v -> {
            rules.setBlockUnknownUid(((Switch) v).isChecked());
        }));
        page.addView(switchRow("Lockdown: блокировать все пользовательские приложения", rules.lockdown(), v -> {
            rules.setLockdown(((Switch) v).isChecked());
        }));
        setPage(page);
    }

    private void showPrivacy() {
        LinearLayout page = page();
        page.addView(card("Аудит приватности", "Оценка строится по заявленным разрешениям: геолокация, камера, микрофон, контакты, SMS, установка APK, overlay и фоновый доступ. Нажатие открывает системные настройки приложения."));
        ListView list = new ListView(this);
        list.setDivider(null);
        list.setDividerHeight(dp(8));
        page.addView(list, vweight(1));
        setDirectPage(page);
        new Thread(() -> {
            List<AppInventory.AppEntry> loaded = apps.isEmpty() ? AppInventory.internetApps(this) : apps;
            ArrayList<AppInventory.AppEntry> risky = new ArrayList<>(loaded);
            Collections.sort(risky, (a, b) -> Integer.compare(b.risk, a.risk));
            handler.post(() -> list.setAdapter(new AppAdapter(risky, true)));
        }, "privacy-load").start();
    }

    private void showSettings() {
        LinearLayout page = page();
        page.addView(switchRow("Запускать защиту после перезагрузки", rules.startOnBoot(), v -> {
            rules.setStartOnBoot(((Switch) v).isChecked());
        }));
        Button battery = button("Исключения оптимизации батареи");
        battery.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)));
        page.addView(battery);
        Button clear = button("Очистить журнал");
        clear.setOnClickListener(v -> { TrafficLog.get().clear(); showNetwork(); });
        page.addView(clear);
        String version = "?";
        try { version = getPackageManager().getPackageInfo(getPackageName(), 0).versionName; } catch (Exception ignored) {}
        page.addView(card("О сборке", "FreekTweak Android " + version + "\nНативный tun2socks: hev-socks5-tunnel 2.20.0 + attribution patch\nABI: arm64-v8a, armeabi-v7a, x86, x86_64\nТрафик не уходит на внешний сервер: релей работает локально на устройстве."));
        setPage(page);
    }

    private final class AppAdapter extends ArrayAdapter<AppInventory.AppEntry> {
        private final boolean privacy;
        AppAdapter(List<AppInventory.AppEntry> items, boolean privacy) {
            super(MainActivity.this, 0, items);
            this.privacy = privacy;
        }
        @Override public View getView(int position, View convertView, ViewGroup parent) {
            AppInventory.AppEntry app = getItem(position);
            LinearLayout row = row();
            row.setPadding(dp(10), dp(9), dp(10), dp(9));
            row.setBackgroundColor(CARD);
            ImageView icon = new ImageView(MainActivity.this);
            if (app.icon != null) icon.setImageDrawable(app.icon);
            row.addView(icon, new LinearLayout.LayoutParams(dp(42), dp(42)));
            LinearLayout mid = column();
            mid.setPadding(dp(10), 0, dp(8), 0);
            mid.addView(text(app.label, 15, TEXT, true));
            String detail;
            if (privacy) detail = "Риск " + app.risk + "/100 · " + (app.dangerous.isEmpty() ? "критичных разрешений нет" : app.dangerous.toString());
            else detail = app.packageName + " · ↓" + TrafficLog.bytes(app.rx) + " ↑" + TrafficLog.bytes(app.tx);
            mid.addView(text(detail, 11, MUTED, false));
            row.addView(mid, hweight(1));
            Button action = button(privacy ? "Открыть" : RulesStore.modeTitle(rules.modeForUid(app.uid)));
            action.setTextSize(11);
            action.setOnClickListener(v -> {
                if (privacy) {
                    Intent i = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.parse("package:" + app.packageName));
                    startActivity(i);
                } else {
                    String current = rules.modeForUid(app.uid);
                    String next = RulesStore.MODE_NEVER.equals(current) ? RulesStore.MODE_ALWAYS
                            : RulesStore.MODE_ALWAYS.equals(current) ? RulesStore.MODE_WIFI
                            : RulesStore.MODE_WIFI.equals(current) ? RulesStore.MODE_MOBILE
                            : RulesStore.MODE_NEVER;
                    rules.setModeForUid(app.uid, next);
                    action.setText(RulesStore.modeTitle(next));
                }
            });
            row.addView(action, new LinearLayout.LayoutParams(dp(104), dp(42)));
            return row;
        }
    }

    private void setDirectPage(LinearLayout page) {
        content.removeAllViews();
        content.addView(page);
    }

    private void setPage(LinearLayout page) {
        content.removeAllViews();
        ScrollView scroll = new ScrollView(this);
        scroll.addView(page);
        content.addView(scroll);
    }

    private LinearLayout page() {
        LinearLayout l = column();
        l.setPadding(dp(12), dp(4), dp(12), dp(18));
        return l;
    }

    private View card(String title, String body) {
        LinearLayout c = column();
        c.setPadding(dp(14), dp(12), dp(14), dp(12));
        c.setBackgroundColor(CARD);
        c.addView(text(title, 16, TEXT, true));
        TextView b = text(body, 13, MUTED, false);
        b.setPadding(0, dp(5), 0, 0);
        c.addView(b);
        return c;
    }

    private View eventCard(String line, int accent) {
        TextView t = text(line, 12, TEXT, false);
        t.setPadding(dp(12), dp(8), dp(12), dp(8));
        t.setBackgroundColor(CARD);
        t.setTextColor(accent);
        return t;
    }

    private View switchRow(String title, boolean checked, View.OnClickListener listener) {
        LinearLayout r = row();
        r.setPadding(dp(8), dp(5), dp(8), dp(5));
        TextView t = text(title, 14, TEXT, false);
        r.addView(t, hweight(1));
        Switch s = new Switch(this);
        s.setChecked(checked);
        s.setOnClickListener(listener);
        r.addView(s);
        return r;
    }

    private LinearLayout column() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    private LinearLayout row() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.HORIZONTAL);
        return l;
    }

    private TextView text(String value, int sp, int color, boolean bold) {
        TextView t = new TextView(this);
        t.setText(value);
        t.setTextSize(sp);
        t.setTextColor(color);
        if (bold) t.setTypeface(Typeface.DEFAULT_BOLD);
        return t;
    }

    private Button button(String value) {
        Button b = new Button(this);
        b.setText(value);
        b.setAllCaps(false);
        b.setTextColor(TEXT);
        return b;
    }

    private LinearLayout.LayoutParams hweight(float w) {
        return new LinearLayout.LayoutParams(0, -2, w);
    }

    private LinearLayout.LayoutParams vweight(float w) {
        return new LinearLayout.LayoutParams(-1, 0, w);
    }

    private int dp(int v) {
        return (int) (v * getResources().getDisplayMetrics().density + 0.5f);
    }
}
