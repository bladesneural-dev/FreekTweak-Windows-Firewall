package com.freektweak.mobile;

import android.app.Activity;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.net.VpnService;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.provider.Settings;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class MainActivity extends Activity {
    private static final int REQ_VPN = 10;

    private static final int BG = Color.rgb(7, 11, 18);
    private static final int BG_2 = Color.rgb(12, 16, 27);
    private static final int CARD = Color.rgb(21, 28, 44);
    private static final int CARD_2 = Color.rgb(28, 37, 56);
    private static final int ELEV = Color.rgb(19, 25, 41);
    private static final int BORDER = Color.rgb(38, 49, 73);
    private static final int BORDER_SOFT = Color.rgb(29, 38, 58);
    private static final int TEXT = Color.rgb(238, 243, 251);
    private static final int TEXT_DIM = Color.rgb(154, 167, 194);
    private static final int TEXT_MUT = Color.rgb(108, 122, 150);
    private static final int ACCENT = Color.rgb(91, 140, 255);
    private static final int ACCENT_SOFT = Color.rgb(116, 159, 255);
    private static final int ACCENT_DIM = Color.rgb(43, 76, 158);
    private static final int CYAN = Color.rgb(34, 211, 238);
    private static final int VIOLET = Color.rgb(154, 107, 255);
    private static final int GREEN = Color.rgb(61, 224, 161);
    private static final int RED = Color.rgb(255, 93, 108);
    private static final int WARN = Color.rgb(255, 181, 69);
    private static final int PINK = Color.rgb(230, 95, 168);
    private static final int SWITCH_OFF = Color.rgb(42, 52, 72);

    private final Handler handler = new Handler();
    private LinearLayout root;
    private FrameLayout content;
    private TextView statusPill;
    private TextView statusDot;
    private RulesStore rules;
    private List<AppInventory.AppEntry> apps = new ArrayList<>();
    private int tab = 0;
    private String logFilter = "Все";
    private final ArrayList<ImageView> navIcons = new ArrayList<>();
    private final ArrayList<TextView> navLabels = new ArrayList<>();
    private final ArrayList<View> navItems = new ArrayList<>();
    private Typeface uiFont;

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
        root.setBackground(backgroundGradient());

        LinearLayout top = row();
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.setPadding(dp(18), statusBarHeight() + dp(8), dp(18), dp(10));

        ImageView logo = new ImageView(this);
        logo.setImageResource(R.mipmap.ic_launcher);
        top.addView(logo, new LinearLayout.LayoutParams(dp(38), dp(38)));

        LinearLayout brand = column();
        brand.setPadding(dp(10), 0, 0, 0);
        brand.addView(text("FreekTweak", 18, TEXT, true));
        TextView subtitle = text("Mobile firewall + Xray", 11, TEXT_MUT, false);
        brand.addView(subtitle);
        top.addView(brand, hweight(1));

        LinearLayout pill = row();
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setPadding(dp(10), dp(6), dp(10), dp(6));
        pill.setBackground(round(ELEV, dp(18), BORDER_SOFT));
        statusDot = text("●", 10, TEXT_MUT, false);
        statusPill = text("OFF", 11, TEXT_DIM, true);
        pill.addView(statusDot);
        pill.addView(statusPill, marginLeft(dp(5)));
        top.addView(pill);
        root.addView(top);

        content = new FrameLayout(this);
        root.addView(content, vweight(1));
        root.addView(bottomNav());
        setContentView(root);
    }

    private View bottomNav() {
        LinearLayout wrap = new LinearLayout(this);
        wrap.setOrientation(LinearLayout.VERTICAL);
        wrap.setPadding(dp(8), dp(6), dp(8), navigationBarHeight() + dp(6));
        wrap.setBackgroundColor(Color.argb(235, 10, 14, 23));

        LinearLayout nav = row();
        nav.setPadding(dp(3), dp(3), dp(3), dp(3));
        nav.setBackground(round(ELEV, dp(20), BORDER_SOFT));
        String[] names = {"Сеть", "Прилож.", "DNS", "Аудит", "Xray", "Ещё"};
        int[] icons = {R.drawable.ic_nav_net, R.drawable.ic_nav_apps, R.drawable.ic_nav_dns,
                R.drawable.ic_nav_audit, R.drawable.ic_nav_xray, R.drawable.ic_nav_more};
        for (int i = 0; i < names.length; i++) {
            final int index = i;
            LinearLayout item = column();
            item.setGravity(Gravity.CENTER);
            item.setPadding(dp(2), dp(6), dp(2), dp(6));
            item.setOnClickListener(v -> showTab(index));
            ImageView icon = new ImageView(this);
            icon.setImageResource(icons[i]);
            icon.setColorFilter(TEXT_MUT);
            TextView label = text(names[i], 9, TEXT_MUT, true);
            label.setSingleLine(true);
            label.setEllipsize(TextUtils.TruncateAt.END);
            item.addView(icon, new LinearLayout.LayoutParams(dp(19), dp(19)));
            item.addView(label, marginTop(dp(2)));
            nav.addView(item, hweight(1));
            navItems.add(item);
            navIcons.add(icon);
            navLabels.add(label);
        }
        wrap.addView(nav);
        return wrap;
    }

    private void updateNav() {
        for (int i = 0; i < navItems.size(); i++) {
            boolean active = i == tab;
            navItems.get(i).setBackground(active ? round(CARD_2, dp(16), activeBorder(tabColor(i))) : null);
            int color = active ? tabColor(i) : TEXT_MUT;
            navLabels.get(i).setTextColor(color);
            navIcons.get(i).setColorFilter(color);
        }
    }

    private int tabColor(int index) {
        if (index == 1) return GREEN;
        if (index == 2) return CYAN;
        if (index == 3) return WARN;
        if (index == 4) return VIOLET;
        return ACCENT_SOFT;
    }

    private int activeBorder(int color) {
        return Color.argb(130, Color.red(color), Color.green(color), Color.blue(color));
    }

    private void updateStatus() {
        boolean on = FirewallVpnService.isRunning();
        statusPill.setText(on ? "ONLINE" : "OFF");
        statusPill.setTextColor(on ? GREEN : TEXT_DIM);
        statusDot.setTextColor(on ? GREEN : TEXT_MUT);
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
        updateNav();
        if (index == 0) showNetwork();
        else if (index == 1) showFirewall();
        else if (index == 2) showDns();
        else if (index == 3) showPrivacy();
        else if (index == 4) showXray();
        else showSettings();
    }

    private void showNetwork() {
        boolean on = FirewallVpnService.isRunning();
        LinearLayout page = page();

        LinearLayout hero = cardShell(ACCENT_DIM);
        hero.addView(text("Защита устройства", 13, TEXT_DIM, true));
        TextView state = text(on ? "VPN активен" : "VPN остановлен", 25, on ? GREEN : TEXT, true);
        state.setPadding(0, dp(4), 0, 0);
        hero.addView(state);
        TextView detail = text(on ? "Трафик фильтруется локально. Xray: " + xrayStateShort()
                : "Нажмите запуск — Android покажет системный запрос VPN только один раз.", 12, TEXT_MUT, false);
        detail.setPadding(0, dp(5), 0, dp(10));
        hero.addView(detail);

        LinearLayout metrics = row();
        metrics.addView(metric("↓ вход", TrafficLog.bytes(TrafficLog.get().downBytes()), CYAN), hweight(1));
        metrics.addView(metric("↑ исход", TrafficLog.bytes(TrafficLog.get().upBytes()), PINK), hweight(1));
        metrics.addView(metric("потоки", String.valueOf(TrafficLog.get().active()), GREEN), hweight(1));
        hero.addView(metrics);

        LinearLayout actions = row();
        Button start = primaryButton(on ? "Перезапустить" : "Запустить защиту");
        Button stop = secondaryButton("Остановить", RED);
        start.setOnClickListener(v -> startVpn());
        stop.setOnClickListener(v -> startService(new Intent(this, FirewallVpnService.class).setAction(FirewallVpnService.ACTION_STOP)));
        actions.addView(start, hweight(1));
        actions.addView(stop, marginLeft(dp(8), hweight(1)));
        hero.addView(actions, marginTop(dp(12)));
        page.addView(hero, marginBottom(dp(12)));

        page.addView(sectionTitle("Живые события"));
        LinearLayout chips = row();
        String[] fs = {"Все", "OK", "XRAY", "БЛОК"};
        for (String f : fs) {
            TextView c = pillText(f, f.equals(logFilter) ? ACCENT_SOFT : TEXT_MUT);
            c.setTextSize(12);
            c.setPadding(dp(12), dp(6), dp(12), dp(6));
            c.setOnClickListener(v -> { logFilter = f; showNetwork(); });
            chips.addView(c, marginLeft(f.equals("Все") ? 0 : dp(6)));
        }
        page.addView(chips, marginBottom(dp(8)));
        List<TrafficLog.Event> events = new ArrayList<>();
        for (TrafficLog.Event e : TrafficLog.get().snapshot())
            if ("Все".equals(logFilter) || logFilter.equals(e.action)) events.add(e);
        if (events.isEmpty()) {
            page.addView(infoCard("Пока пусто", "Соединения приложений появятся здесь после запуска защиты."));
        }
        int count = 0;
        for (TrafficLog.Event e : events) {
            if (++count > 30) break;
            page.addView(eventView(e), marginBottom(dp(7)));
        }
        setPage(page);
    }

    private String xrayStateShort() {
        XrayManager xray = XrayManager.get(this);
        if (!xray.enabled()) return "выключен";
        return xray.active() ? "активен" : "ожидает перезапуск";
    }

    private void showFirewall() {
        LinearLayout page = page();
        page.addView(infoCard("Файрвол приложений", "Верхняя кнопка — блокировка (везде / Wi-Fi / LTE). Нижняя — маршрут: Авто (глобальный Xray), Xray (только через прокси, fail-closed) или Direct."), marginBottom(dp(10)));
        LinearLayout loading = infoCard("Загрузка приложений", "Сканирую установленные пакеты и сетевую статистику…");
        page.addView(loading, marginBottom(dp(8)));
        ListView list = styledList();
        page.addView(list, vweight(1));
        setDirectPage(page);
        new Thread(() -> {
            List<AppInventory.AppEntry> loaded = AppInventory.internetApps(this);
            handler.post(() -> {
                apps = loaded;
                loading.setVisibility(View.GONE);
                list.setAdapter(new AppAdapter(apps, false));
            });
        }, "apps-load").start();
    }

    private void showDns() {
        LinearLayout page = page();
        page.addView(infoCard("DNS и доменные фильтры", "Mapped-DNS сохраняет реальные домены даже когда приложение затем подключается по IP. Приложения с собственным DoH/DoT могут обходить доменную фильтрацию, но per-app firewall продолжает работать."), marginBottom(dp(10)));
        page.addView(switchCard("Мобильная телеметрия", "Блокировать типовые аналитические endpoint'ы мобильных сервисов", rules.category("bl_mobile"), v -> rules.setCategory("bl_mobile", ((Switch) v).isChecked())), marginBottom(dp(8)));
        page.addView(switchCard("Рекламные домены", "Фильтровать известные рекламные сети", rules.category("bl_ads"), v -> rules.setCategory("bl_ads", ((Switch) v).isChecked())), marginBottom(dp(8)));
        page.addView(switchCard("Трекеры", "Блокировать аналитику и трекинговые домены", rules.category("bl_trackers"), v -> rules.setCategory("bl_trackers", ((Switch) v).isChecked())), marginBottom(dp(8)));
        page.addView(switchCard("Блокировать неопознанные UID", "Fail-closed для соединений, которые Android не смог сопоставить с приложением", rules.blockUnknownUid(), v -> rules.setBlockUnknownUid(((Switch) v).isChecked())), marginBottom(dp(8)));
        page.addView(switchCard("Lockdown", "Блокировать все пользовательские приложения", rules.lockdown(), v -> rules.setLockdown(((Switch) v).isChecked()), RED), marginBottom(dp(8)));
        setPage(page);
    }

    private void showPrivacy() {
        LinearLayout page = page();
        page.addView(infoCard("Аудит приватности", "Оценка строится по заявленным разрешениям: геолокация, камера, микрофон, контакты, SMS, overlay, фоновый доступ. Нажатие открывает системные настройки приложения."), marginBottom(dp(10)));
        LinearLayout loading = infoCard("Анализ разрешений", "Собираю risk-score установленных приложений…");
        page.addView(loading, marginBottom(dp(8)));
        ListView list = styledList();
        page.addView(list, vweight(1));
        setDirectPage(page);
        new Thread(() -> {
            List<AppInventory.AppEntry> loaded = apps.isEmpty() ? AppInventory.internetApps(this) : apps;
            ArrayList<AppInventory.AppEntry> risky = new ArrayList<>(loaded);
            Collections.sort(risky, (a, b) -> Integer.compare(b.risk, a.risk));
            handler.post(() -> {
                loading.setVisibility(View.GONE);
                list.setAdapter(new AppAdapter(risky, true));
            });
        }, "privacy-load").start();
    }

    private void showXray() {
        XrayManager xray = XrayManager.get(this);
        LinearLayout page = page();

        LinearLayout hero = cardShell(xray.enabled() ? ACCENT_DIM : BORDER_SOFT);
        hero.addView(text("Xray upstream", 20, TEXT, true));
        hero.addView(text("VLESS Reality · VMess · Trojan · Shadowsocks · Xray JSON", 12, TEXT_DIM, false), marginTop(dp(4)));
        String state = xray.active() ? "активен" : (xray.enabled() ? "включён · нужен перезапуск" : "выключен");
        hero.addView(statusChip(state, xray.active() ? GREEN : (xray.enabled() ? WARN : TEXT_MUT)), marginTop(dp(10)));
        page.addView(hero, marginBottom(dp(10)));

        page.addView(switchCard("Использовать Xray", "Разрешённый трафик будет уходить в выбранный outbound внутри одного VPN-слота", xray.enabled(), v -> xray.setEnabled(((Switch) v).isChecked())), marginBottom(dp(10)));

        EditText name = input("Название профиля", xray.profileName(), 1);
        page.addView(name, marginBottom(dp(8)));
        EditText config = input("vless://… / vmess://… / trojan://… / ss://… или Xray JSON", xray.configText(), 8);
        page.addView(config, marginBottom(dp(8)));

        LinearLayout actions = row();
        Button save = primaryButton("Сохранить и проверить");
        Button clear = secondaryButton("Очистить", RED);
        actions.addView(save, hweight(1));
        actions.addView(clear, marginLeft(dp(8), hweight(1)));
        page.addView(actions, marginBottom(dp(10)));

        save.setOnClickListener(v -> {
            String value = config.getText().toString().trim();
            xray.setProfileName(name.getText().toString().trim());
            xray.setConfigText(value);
            save.setEnabled(false);
            new Thread(() -> {
                String message;
                boolean ok = false;
                try {
                    if (value.isEmpty()) throw new IllegalStateException("конфигурация пустая");
                    xray.validateConfig(value);
                    message = "Конфигурация валидна. Перезапустите защиту.";
                    ok = true;
                } catch (Throwable t) {
                    message = "Ошибка Xray: " + t.getMessage();
                }
                boolean finalOk = ok;
                final String finalMessage = message;
                handler.post(() -> {
                    save.setEnabled(true);
                    Toast.makeText(this, finalMessage, Toast.LENGTH_LONG).show();
                    if (finalOk) showXray();
                });
            }, "xray-validate").start();
        });
        clear.setOnClickListener(v -> {
            xray.setConfigText("");
            xray.setProfileName("");
            xray.setEnabled(false);
            showXray();
        });

        page.addView(infoCard("Состояние", "Xray core " + XrayManager.version()
                + "\nInbound: 127.0.0.1 · случайный порт"
                + "\nПосле изменения профиля перезапустите защиту. При ошибке Xray VPN завершается fail-closed, без скрытого direct fallback."));
        setPage(page);
    }

    private void showSettings() {
        LinearLayout page = page();
        page.addView(switchCard("Автозапуск защиты", "Запускать VPN после перезагрузки устройства", rules.startOnBoot(), v -> rules.setStartOnBoot(((Switch) v).isChecked())), marginBottom(dp(10)));

        LinearLayout gps = cardShell(BORDER_SOFT);
        gps.addView(text("GPS spoof", 16, TEXT, true));
        gps.addView(text("Работает только если FreekTweak выбран как приложение mock location в настройках разработчика. Без root Android не позволяет незаметно подменять геопозицию.", 11, TEXT_MUT, false), marginTop(dp(4)));
        EditText lat = input("Широта · например 55.7558", "55.7558", 1);
        EditText lon = input("Долгота · например 37.6173", "37.6173", 1);
        gps.addView(lat, marginTop(dp(8)));
        gps.addView(lon, marginTop(dp(8)));
        LinearLayout gpsActions = row();
        Button gpsStart = primaryButton(LocationSpoofService.isRunning() ? "Обновить точку" : "Включить spoof");
        Button gpsStop = secondaryButton("Стоп", RED);
        gpsActions.addView(gpsStart, hweight(1));
        gpsActions.addView(gpsStop, marginLeft(dp(8), hweight(1)));
        gps.addView(gpsActions, marginTop(dp(8)));
        Button devSettings = ghostButton("Настройки разработчика", ACCENT_SOFT);
        devSettings.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)));
        gps.addView(devSettings, marginTop(dp(8)));
        gpsStart.setOnClickListener(v -> {
            try {
                if (checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[]{android.Manifest.permission.ACCESS_FINE_LOCATION, android.Manifest.permission.ACCESS_COARSE_LOCATION}, 44);
                    Toast.makeText(this, "Разрешите геолокацию, затем нажмите включить ещё раз", Toast.LENGTH_LONG).show();
                    return;
                }
                double la = Double.parseDouble(lat.getText().toString().trim());
                double lo = Double.parseDouble(lon.getText().toString().trim());
                Intent intent = new Intent(this, LocationSpoofService.class)
                        .setAction(LocationSpoofService.ACTION_START)
                        .putExtra("lat", la)
                        .putExtra("lon", lo);
                startForegroundService(intent);
                Toast.makeText(this, "GPS spoof запускается. Выберите FreekTweak как mock location app.", Toast.LENGTH_LONG).show();
            } catch (Exception e) {
                Toast.makeText(this, "Некорректные координаты", Toast.LENGTH_LONG).show();
            }
        });
        gpsStop.setOnClickListener(v -> startService(new Intent(this, LocationSpoofService.class).setAction(LocationSpoofService.ACTION_STOP)));
        page.addView(gps, marginBottom(dp(10)));

        LinearLayout actionsCard = cardShell(BORDER_SOFT);
        actionsCard.addView(text("Система", 16, TEXT, true));
        Button battery = secondaryButton("Оптимизация батареи", ACCENT_SOFT);
        battery.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)));
        Button clear = secondaryButton("Очистить журнал", WARN);
        clear.setOnClickListener(v -> { TrafficLog.get().clear(); showNetwork(); });
        actionsCard.addView(battery, marginTop(dp(10)));
        actionsCard.addView(clear, marginTop(dp(8)));
        page.addView(actionsCard, marginBottom(dp(10)));

        String version = "?";
        try { version = getPackageManager().getPackageInfo(getPackageName(), 0).versionName; } catch (Exception ignored) {}
        page.addView(infoCard("О сборке", "FreekTweak Android " + version
                + "\nNative tunnel: hev-socks5-tunnel 2.20.0 + attribution patch"
                + "\nXray core: " + XrayManager.version()
                + "\nABI: arm64-v8a · armeabi-v7a · x86 · x86_64"));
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
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(dp(12), dp(10), dp(12), dp(10));
            row.setBackground(round(CARD, dp(15), BORDER_SOFT));

            ImageView icon = new ImageView(MainActivity.this);
            if (app.icon != null) icon.setImageDrawable(app.icon);
            row.addView(icon, new LinearLayout.LayoutParams(dp(42), dp(42)));

            LinearLayout mid = column();
            mid.setPadding(dp(11), 0, dp(8), 0);
            TextView title = text(app.label, 15, TEXT, true);
            title.setSingleLine(true);
            title.setEllipsize(TextUtils.TruncateAt.END);
            mid.addView(title);
            String detail;
            if (privacy) detail = "Риск " + app.risk + "/100 · " + permissionSummary(app.dangerous);
            else detail = app.packageName + " · ↓" + TrafficLog.bytes(app.rx) + " ↑" + TrafficLog.bytes(app.tx);
            TextView sub = text(detail, 11, TEXT_MUT, false);
            sub.setSingleLine(true);
            sub.setEllipsize(TextUtils.TruncateAt.END);
            mid.addView(sub);
            row.addView(mid, hweight(1));

            if (privacy) {
                TextView risk = pillText(String.valueOf(app.risk), riskColor(app.risk));
                row.addView(risk);
                Button action = ghostButton("Открыть", ACCENT_SOFT);
                action.setOnClickListener(v -> startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.parse("package:" + app.packageName))));
                row.addView(action, marginLeft(dp(7), new LinearLayout.LayoutParams(dp(94), dp(40))));
            } else {
                String mode = rules.modeForUid(app.uid);
                Button action = modeButton(mode);
                action.setOnClickListener(v -> {
                    String current = rules.modeForUid(app.uid);
                    String next = RulesStore.MODE_NEVER.equals(current) ? RulesStore.MODE_ALWAYS
                            : RulesStore.MODE_ALWAYS.equals(current) ? RulesStore.MODE_WIFI
                            : RulesStore.MODE_WIFI.equals(current) ? RulesStore.MODE_MOBILE
                            : RulesStore.MODE_NEVER;
                    rules.setModeForUid(app.uid, next);
                    action.setText(RulesStore.modeTitle(next));
                    styleModeButton(action, next);
                });
                LinearLayout btns = column();
                btns.addView(action, new LinearLayout.LayoutParams(dp(96), dp(36)));
                Button route = ghostButton(RulesStore.routeTitle(rules.routeForUid(app.uid)), VIOLET);
                route.setOnClickListener(v -> {
                    String cur = rules.routeForUid(app.uid);
                    String next = RulesStore.ROUTE_AUTO.equals(cur) ? RulesStore.ROUTE_XRAY
                            : RulesStore.ROUTE_XRAY.equals(cur) ? RulesStore.ROUTE_DIRECT : RulesStore.ROUTE_AUTO;
                    rules.setRouteForUid(app.uid, next);
                    route.setText(RulesStore.routeTitle(next));
                });
                LinearLayout.LayoutParams rp = new LinearLayout.LayoutParams(dp(96), dp(32));
                rp.topMargin = dp(5);
                btns.addView(route, rp);
                row.addView(btns);
            }
            return row;
        }
    }

    private String permissionSummary(List<String> dangerous) {
        if (dangerous.isEmpty()) return "критичных разрешений нет";
        int count = Math.min(3, dangerous.size());
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < count; i++) {
            if (i > 0) out.append(", ");
            out.append(dangerous.get(i));
        }
        if (dangerous.size() > count) out.append(" +").append(dangerous.size() - count);
        return out.toString();
    }

    private int riskColor(int risk) {
        if (risk >= 70) return RED;
        if (risk >= 35) return WARN;
        return GREEN;
    }

    private View eventView(TrafficLog.Event e) {
        LinearLayout item = column();
        item.setPadding(dp(12), dp(9), dp(12), dp(9));
        item.setBackground(round(CARD, dp(13), BORDER_SOFT));

        LinearLayout first = row();
        first.setGravity(Gravity.CENTER_VERTICAL);
        int color = "БЛОК".equals(e.action) || "ОШИБКА".equals(e.action) ? RED : ("XRAY".equals(e.action) ? VIOLET : GREEN);
        first.addView(pillText(e.proto, color));
        TextView target = text(e.target.isEmpty() ? "local" : e.target, 12, TEXT, true);
        target.setSingleLine(true);
        target.setEllipsize(TextUtils.TruncateAt.END);
        target.setPadding(dp(8), 0, 0, 0);
        first.addView(target, hweight(1));
        first.addView(pillText(e.action, color), marginLeft(dp(6)));
        item.addView(first);

        String bottom = e.app + (e.detail == null || e.detail.isEmpty() ? "" : " · " + e.detail);
        TextView sub = text(bottom, 11, TEXT_MUT, false);
        sub.setSingleLine(true);
        sub.setEllipsize(TextUtils.TruncateAt.END);
        sub.setPadding(0, dp(4), 0, 0);
        item.addView(sub);
        return item;
    }

    private View metric(String label, String value, int color) {
        LinearLayout m = column();
        m.setPadding(dp(9), dp(8), dp(9), dp(8));
        m.setBackground(round(CARD_2, dp(13), BORDER_SOFT));
        TextView v = text(value, 14, color, true);
        v.setSingleLine(true);
        m.addView(v);
        m.addView(text(label, 10, TEXT_MUT, false));
        return m;
    }

    private LinearLayout infoCard(String title, String body) {
        LinearLayout c = cardShell(BORDER_SOFT);
        c.addView(text(title, 16, TEXT, true));
        TextView b = text(body, 12, TEXT_DIM, false);
        b.setPadding(0, dp(5), 0, 0);
        c.addView(b);
        return c;
    }

    private LinearLayout cardShell(int borderColor) {
        LinearLayout c = column();
        c.setPadding(dp(14), dp(13), dp(14), dp(13));
        c.setBackground(cardBackground(borderColor));
        return c;
    }

    private TextView sectionTitle(String value) {
        TextView t = text(value, 15, TEXT, true);
        t.setPadding(dp(3), dp(2), 0, dp(7));
        return t;
    }

    private View switchCard(String title, String subtitle, boolean checked, View.OnClickListener listener) {
        return switchCard(title, subtitle, checked, listener, ACCENT);
    }

    private View switchCard(String title, String subtitle, boolean checked, View.OnClickListener listener, int accent) {
        LinearLayout card = row();
        card.setGravity(Gravity.CENTER_VERTICAL);
        card.setPadding(dp(14), dp(10), dp(12), dp(10));
        card.setBackground(round(CARD, dp(16), BORDER_SOFT));
        LinearLayout mid = column();
        mid.addView(text(title, 14, TEXT, true));
        TextView sub = text(subtitle, 11, TEXT_MUT, false);
        sub.setPadding(0, dp(3), 0, 0);
        mid.addView(sub);
        card.addView(mid, hweight(1));
        Switch s = new Switch(this);
        s.setChecked(checked);
        tintSwitch(s, accent);
        s.setOnClickListener(listener);
        card.addView(s);
        return card;
    }

    private void tintSwitch(Switch s, int accent) {
        if (Build.VERSION.SDK_INT < 21) return;
        int[][] states = new int[][]{{android.R.attr.state_checked}, {}};
        s.setThumbTintList(new ColorStateList(states, new int[]{accent, TEXT_MUT}));
        s.setTrackTintList(new ColorStateList(states, new int[]{withAlpha(accent, 105), SWITCH_OFF}));
    }

    private int withAlpha(int color, int alpha) {
        return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color));
    }

    private EditText input(String hint, String value, int lines) {
        EditText e = new EditText(this);
        e.setHint(hint);
        e.setText(value);
        e.setTextColor(TEXT);
        e.setHintTextColor(TEXT_MUT);
        e.setBackground(round(CARD, dp(15), BORDER_SOFT));
        e.setPadding(dp(13), dp(10), dp(13), dp(10));
        e.setTextSize(13);
        e.setTypeface(font());
        e.setMinLines(lines);
        e.setMaxLines(Math.max(lines, 12));
        e.setGravity(Gravity.TOP);
        e.setVerticalScrollBarEnabled(true);
        return e;
    }

    private ListView styledList() {
        ListView list = new ListView(this);
        list.setDivider(null);
        list.setDividerHeight(dp(8));
        list.setClipToPadding(false);
        list.setPadding(0, dp(2), 0, dp(12));
        return list;
    }

    private TextView pillText(String value, int color) {
        TextView t = text(value, 10, color, true);
        t.setGravity(Gravity.CENTER);
        t.setPadding(dp(7), dp(3), dp(7), dp(3));
        t.setBackground(round(withAlpha(color, 25), dp(10), withAlpha(color, 90)));
        return t;
    }

    private TextView statusChip(String value, int color) {
        TextView t = pillText(value, color);
        t.setTextSize(11);
        return t;
    }

    private Button primaryButton(String value) {
        Button b = buttonBase(value, Color.WHITE);
        b.setBackground(gradient(ACCENT_SOFT, ACCENT, dp(14)));
        return b;
    }

    private Button secondaryButton(String value, int color) {
        Button b = buttonBase(value, color);
        b.setBackground(round(CARD_2, dp(14), withAlpha(color, 100)));
        return b;
    }

    private Button ghostButton(String value, int color) {
        Button b = buttonBase(value, color);
        b.setTextSize(11);
        b.setBackground(round(ELEV, dp(12), BORDER_SOFT));
        return b;
    }

    private Button modeButton(String mode) {
        Button b = buttonBase(RulesStore.modeTitle(mode), TEXT_DIM);
        b.setTextSize(11);
        styleModeButton(b, mode);
        return b;
    }

    private void styleModeButton(Button b, String mode) {
        int color = RulesStore.MODE_NEVER.equals(mode) ? TEXT_DIM
                : RulesStore.MODE_ALWAYS.equals(mode) ? RED
                : RulesStore.MODE_WIFI.equals(mode) ? CYAN : WARN;
        b.setTextColor(color);
        b.setBackground(round(ELEV, dp(12), withAlpha(color, 100)));
    }

    private Button buttonBase(String value, int color) {
        Button b = new Button(this);
        b.setText(value);
        b.setAllCaps(false);
        b.setTextColor(color);
        b.setTextSize(13);
        b.setTypeface(font(), Typeface.BOLD);
        b.setMinHeight(0);
        b.setMinimumHeight(0);
        b.setPadding(dp(8), dp(8), dp(8), dp(8));
        return b;
    }

    private void setDirectPage(LinearLayout page) {
        content.removeAllViews();
        content.addView(page);
    }

    private void setPage(LinearLayout page) {
        content.removeAllViews();
        ScrollView scroll = new ScrollView(this);
        scroll.setClipToPadding(false);
        scroll.addView(page);
        content.addView(scroll);
    }

    private LinearLayout page() {
        LinearLayout l = column();
        l.setPadding(dp(12), dp(4), dp(12), dp(14));
        return l;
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

    private Typeface font() {
        if (uiFont == null) {
            try { uiFont = getResources().getFont(R.font.manrope); }
            catch (Exception e) { uiFont = Typeface.DEFAULT; }
        }
        return uiFont;
    }

    private TextView text(String value, int sp, int color, boolean bold) {
        TextView t = new TextView(this);
        t.setText(value);
        t.setTextSize(sp);
        t.setTextColor(color);
        t.setTypeface(font(), bold ? Typeface.BOLD : Typeface.NORMAL);
        return t;
    }

    private GradientDrawable backgroundGradient() {
        return new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{Color.rgb(10, 15, 26), BG_2, BG});
    }

    private GradientDrawable cardBackground(int borderColor) {
        GradientDrawable g = new GradientDrawable(GradientDrawable.Orientation.TL_BR,
                new int[]{CARD, Color.rgb(17, 23, 38)});
        g.setCornerRadius(dp(18));
        g.setStroke(Math.max(1, dp(1) / 2), borderColor);
        return g;
    }

    private GradientDrawable round(int color, int radius, int border) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(color);
        g.setCornerRadius(radius);
        g.setStroke(Math.max(1, dp(1) / 2), border);
        return g;
    }

    private GradientDrawable gradient(int start, int end, int radius) {
        GradientDrawable g = new GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, new int[]{start, end});
        g.setCornerRadius(radius);
        return g;
    }

    private LinearLayout.LayoutParams hweight(float w) {
        return new LinearLayout.LayoutParams(0, -2, w);
    }

    private LinearLayout.LayoutParams vweight(float w) {
        return new LinearLayout.LayoutParams(-1, 0, w);
    }

    private LinearLayout.LayoutParams marginTop(int top) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = top;
        return lp;
    }

    private LinearLayout.LayoutParams marginBottom(int bottom) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.bottomMargin = bottom;
        return lp;
    }

    private LinearLayout.LayoutParams marginLeft(int left) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
        lp.leftMargin = left;
        return lp;
    }

    private LinearLayout.LayoutParams marginLeft(int left, LinearLayout.LayoutParams base) {
        base.leftMargin = left;
        return base;
    }

    private int statusBarHeight() {
        int id = getResources().getIdentifier("status_bar_height", "dimen", "android");
        return id > 0 ? getResources().getDimensionPixelSize(id) : dp(24);
    }

    private int navigationBarHeight() {
        int id = getResources().getIdentifier("navigation_bar_height", "dimen", "android");
        return id > 0 ? getResources().getDimensionPixelSize(id) : dp(16);
    }

    private int dp(int v) {
        return (int) (v * getResources().getDisplayMetrics().density + 0.5f);
    }
}
