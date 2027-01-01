package com.freektweak.mobile

import android.app.Activity
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast

class MainActivity : Activity() {
    private val handler = Handler()
    private lateinit var root: LinearLayout
    private lateinit var content: FrameLayout
    private lateinit var statusPill: TextView
    private lateinit var statusDot: TextView
    private lateinit var rules: RulesStore
    private var apps: List<AppInventory.AppEntry> = ArrayList()
    private var tab = 0
    private var logFilter = "Все"
    private val navIcons = ArrayList<ImageView>()
    private val navLabels = ArrayList<TextView>()
    private val navItems = ArrayList<View>()
    private var uiFont: Typeface? = null

    private val ticker = object : Runnable {
        override fun run() {
            updateStatus()
            if (tab == 0) showNetwork()
            handler.postDelayed(this, 1500)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        rules = RulesStore(this)
        buildShell()
        showTab(0)
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 3)
        }
    }

    override fun onResume() {
        super.onResume()
        updateStatus()
        handler.post(ticker)
    }

    override fun onPause() {
        handler.removeCallbacks(ticker)
        super.onPause()
    }

    private fun buildShell() {
        root = column()
        root.background = backgroundGradient()

        val top = row()
        top.gravity = Gravity.CENTER_VERTICAL
        top.setPadding(dp(18), statusBarHeight() + dp(8), dp(18), dp(10))

        val logo = ImageView(this)
        logo.setImageResource(R.mipmap.ic_launcher)
        top.addView(logo, LinearLayout.LayoutParams(dp(38), dp(38)))

        val brand = column()
        brand.setPadding(dp(10), 0, 0, 0)
        brand.addView(text("FreekTweak", 18, TEXT, true))
        val subtitle = text("Mobile firewall + Xray", 11, TEXT_MUT, false)
        brand.addView(subtitle)
        top.addView(brand, hweight(1f))

        val pill = row()
        pill.gravity = Gravity.CENTER_VERTICAL
        pill.setPadding(dp(10), dp(6), dp(10), dp(6))
        pill.background = round(ELEV, dp(18), BORDER_SOFT)
        statusDot = text("●", 10, TEXT_MUT, false)
        statusPill = text("OFF", 11, TEXT_DIM, true)
        pill.addView(statusDot)
        pill.addView(statusPill, marginLeft(dp(5)))
        top.addView(pill)
        root.addView(top)

        content = FrameLayout(this)
        root.addView(content, vweight(1f))
        root.addView(bottomNav())
        setContentView(root)
    }

    private fun bottomNav(): View {
        val wrap = LinearLayout(this)
        wrap.orientation = LinearLayout.VERTICAL
        wrap.setPadding(dp(8), dp(6), dp(8), navigationBarHeight() + dp(6))
        wrap.setBackgroundColor(Color.argb(235, 10, 14, 23))

        val nav = row()
        nav.setPadding(dp(3), dp(3), dp(3), dp(3))
        nav.background = round(ELEV, dp(20), BORDER_SOFT)
        val names = arrayOf("Сеть", "Прилож.", "DNS", "Аудит", "Xray", "Ещё")
        val icons = intArrayOf(
            R.drawable.ic_nav_net, R.drawable.ic_nav_apps, R.drawable.ic_nav_dns,
            R.drawable.ic_nav_audit, R.drawable.ic_nav_xray, R.drawable.ic_nav_more,
        )
        for (i in names.indices) {
            val item = column()
            item.gravity = Gravity.CENTER
            item.setPadding(dp(2), dp(6), dp(2), dp(6))
            item.setOnClickListener { showTab(i) }
            val icon = ImageView(this)
            icon.setImageResource(icons[i])
            icon.setColorFilter(TEXT_MUT)
            val label = text(names[i], 9, TEXT_MUT, true)
            label.setSingleLine(true)
            label.ellipsize = TextUtils.TruncateAt.END
            item.addView(icon, LinearLayout.LayoutParams(dp(19), dp(19)))
            item.addView(label, marginTop(dp(2)))
            nav.addView(item, hweight(1f))
            navItems.add(item)
            navIcons.add(icon)
            navLabels.add(label)
        }
        wrap.addView(nav)
        return wrap
    }

    private fun updateNav() {
        for (i in navItems.indices) {
            val active = i == tab
            navItems[i].background = if (active) round(CARD_2, dp(16), activeBorder(tabColor(i))) else null
            val color = if (active) tabColor(i) else TEXT_MUT
            navLabels[i].setTextColor(color)
            navIcons[i].setColorFilter(color)
        }
    }

    private fun tabColor(index: Int): Int {
        if (index == 1) return GREEN
        if (index == 2) return CYAN
        if (index == 3) return WARN
        if (index == 4) return VIOLET
        return ACCENT_SOFT
    }

    private fun activeBorder(color: Int): Int =
        Color.argb(130, Color.red(color), Color.green(color), Color.blue(color))

    private fun updateStatus() {
        val on = FirewallVpnService.isRunning()
        statusPill.text = if (on) "ONLINE" else "OFF"
        statusPill.setTextColor(if (on) GREEN else TEXT_DIM)
        statusDot.setTextColor(if (on) GREEN else TEXT_MUT)
    }

    private fun startVpn() {
        val permission = VpnService.prepare(this)
        if (permission != null) {
            @Suppress("DEPRECATION")
            startActivityForResult(permission, REQ_VPN)
        } else {
            startForegroundService(Intent(this, FirewallVpnService::class.java))
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == REQ_VPN && resultCode == RESULT_OK) {
            startForegroundService(Intent(this, FirewallVpnService::class.java))
        }
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
    }

    private fun showTab(index: Int) {
        tab = index
        updateNav()
        when (index) {
            0 -> showNetwork()
            1 -> showFirewall()
            2 -> showDns()
            3 -> showPrivacy()
            4 -> showXray()
            else -> showSettings()
        }
    }

    private fun showNetwork() {
        val on = FirewallVpnService.isRunning()
        val page = page()

        val hero = cardShell(ACCENT_DIM)
        hero.addView(text("Защита устройства", 13, TEXT_DIM, true))
        val state = text(if (on) "VPN активен" else "VPN остановлен", 25, if (on) GREEN else TEXT, true)
        state.setPadding(0, dp(4), 0, 0)
        hero.addView(state)
        val detail = text(
            if (on) "Трафик фильтруется локально. Xray: " + xrayStateShort()
            else "Нажмите запуск — Android покажет системный запрос VPN только один раз.",
            12, TEXT_MUT, false,
        )
        detail.setPadding(0, dp(5), 0, dp(10))
        hero.addView(detail)

        val metrics = row()
        metrics.addView(metric("↓ вход", TrafficLog.bytes(TrafficLog.downBytes()), CYAN), hweight(1f))
        metrics.addView(metric("↑ исход", TrafficLog.bytes(TrafficLog.upBytes()), PINK), hweight(1f))
        metrics.addView(metric("потоки", TrafficLog.active().toString(), GREEN), hweight(1f))
        hero.addView(metrics)

        val actions = row()
        val start = primaryButton(if (on) "Перезапустить" else "Запустить защиту")
        val stop = secondaryButton("Остановить", RED)
        start.setOnClickListener { startVpn() }
        stop.setOnClickListener {
            startService(Intent(this, FirewallVpnService::class.java).setAction(FirewallVpnService.ACTION_STOP))
        }
        actions.addView(start, hweight(1f))
        actions.addView(stop, marginLeft(dp(8), hweight(1f)))
        hero.addView(actions, marginTop(dp(12)))
        page.addView(hero, marginBottom(dp(12)))

        page.addView(sectionTitle("Живые события"))
        val chips = row()
        val fs = arrayOf("Все", "OK", "XRAY", "БЛОК")
        for (f in fs) {
            val c = pillText(f, if (f == logFilter) ACCENT_SOFT else TEXT_MUT)
            c.textSize = 12f
            c.setPadding(dp(12), dp(6), dp(12), dp(6))
            c.setOnClickListener {
                logFilter = f
                showNetwork()
            }
            chips.addView(c, marginLeft(if (f == "Все") 0 else dp(6)))
        }
        page.addView(chips, marginBottom(dp(8)))
        val events = ArrayList<TrafficLog.Event>()
        for (e in TrafficLog.snapshot()) {
            if ("Все" == logFilter || logFilter == e.action) events.add(e)
        }
        if (events.isEmpty()) {
            page.addView(infoCard("Пока пусто", "Соединения приложений появятся здесь после запуска защиты."))
        }
        var count = 0
        for (e in events) {
            if (++count > 30) break
            page.addView(eventView(e), marginBottom(dp(7)))
        }
        setPage(page)
    }

    private fun xrayStateShort(): String {
        val xray = XrayManager.get(this)
        if (!xray.enabled()) return "выключен"
        return if (xray.active()) "активен" else "ожидает перезапуск"
    }

    private fun showFirewall() {
        val page = page()
        page.addView(
            infoCard(
                "Файрвол приложений",
                "Верхняя кнопка — блокировка (везде / Wi-Fi / LTE). Нижняя — маршрут: Авто (глобальный Xray), Xray (только через прокси, fail-closed) или Direct.",
            ),
            marginBottom(dp(10)),
        )
        val loading = infoCard("Загрузка приложений", "Сканирую установленные пакеты и сетевую статистику…")
        page.addView(loading, marginBottom(dp(8)))
        val list = styledList()
        page.addView(list, vweight(1f))
        setDirectPage(page)
        Thread({
            val loaded = AppInventory.internetApps(this)
            handler.post {
                apps = loaded
                loading.visibility = View.GONE
                list.adapter = AppAdapter(apps, false)
            }
        }, "apps-load").start()
    }

    private fun showDns() {
        val page = page()
        page.addView(
            infoCard(
                "DNS и доменные фильтры",
                "Mapped-DNS сохраняет реальные домены даже когда приложение затем подключается по IP. Приложения с собственным DoH/DoT могут обходить доменную фильтрацию, но per-app firewall продолжает работать.",
            ),
            marginBottom(dp(10)),
        )
        page.addView(
            switchCard(
                "Мобильная телеметрия", "Блокировать типовые аналитические endpoint'ы мобильных сервисов",
                rules.category("bl_mobile"),
                { v -> rules.setCategory("bl_mobile", (v as Switch).isChecked) },
            ),
            marginBottom(dp(8)),
        )
        page.addView(
            switchCard(
                "Рекламные домены", "Фильтровать известные рекламные сети",
                rules.category("bl_ads"),
                { v -> rules.setCategory("bl_ads", (v as Switch).isChecked) },
            ),
            marginBottom(dp(8)),
        )
        page.addView(
            switchCard(
                "Трекеры", "Блокировать аналитику и трекинговые домены",
                rules.category("bl_trackers"),
                { v -> rules.setCategory("bl_trackers", (v as Switch).isChecked) },
            ),
            marginBottom(dp(8)),
        )
        page.addView(
            switchCard(
                "Блокировать неопознанные UID", "Fail-closed для соединений, которые Android не смог сопоставить с приложением",
                rules.blockUnknownUid(),
                { v -> rules.setBlockUnknownUid((v as Switch).isChecked) },
            ),
            marginBottom(dp(8)),
        )
        page.addView(
            switchCard(
                "Lockdown", "Блокировать все пользовательские приложения",
                rules.lockdown(),
                { v -> rules.setLockdown((v as Switch).isChecked) },
                RED,
            ),
            marginBottom(dp(8)),
        )
        setPage(page)
    }

    private fun showPrivacy() {
        val page = page()
        val loading = infoCard("Аудит без root", "Проверяю источники установки, разрешения и особые доступы…")
        page.addView(loading, marginBottom(dp(8)))
        setDirectPage(page)
        Thread({
            val loaded = if (apps.isEmpty()) AppInventory.internetApps(this) else apps
            val report = AuditEngine.analyze(this, loaded)
            val risky = ArrayList(report.apps)
            risky.sortWith { a, b -> b.risk.compareTo(a.risk) }
            handler.post { renderPrivacy(report, risky) }
        }, "privacy-load").start()
    }

    private fun renderPrivacy(report: AuditEngine.Report, risky: List<AppInventory.AppEntry>) {
        val page = page()

        // ---- summary ------------------------------------------------------
        val summary = cardShell(ACCENT_DIM)
        summary.addView(text("Аудит без root", 17, TEXT, true))
        val metrics = row()
        metrics.setPadding(0, dp(9), 0, 0)
        metrics.addView(
            metric(
                "сторонних", report.sideloaded.toString(),
                if (report.sideloaded > 0) WARN else GREEN,
            ),
            hweight(1f),
        )
        metrics.addView(
            metric(
                "высокий риск", report.highRisk.toString(),
                if (report.highRisk > 0) RED else GREEN,
            ),
            hweight(1f),
        )
        metrics.addView(
            metric(
                "особый доступ", report.specialAccess.toString(),
                if (report.specialAccess > 0) WARN else GREEN,
            ),
            hweight(1f),
        )
        summary.addView(metrics)
        page.addView(summary, marginBottom(dp(10)))

        // ---- scrollable: recommendations + full list ----------------------
        val scroll = ScrollView(this)
        val body = column()
        body.setPadding(0, 0, 0, dp(20))
        scroll.addView(body)

        body.addView(sectionTitle("Рекомендации"))
        var shown = 0
        for (rec in report.recommendations) {
            if (shown >= 12) break
            shown++
            val color = when (rec.severity) {
                AuditEngine.Recommendation.HIGH -> RED
                AuditEngine.Recommendation.MEDIUM -> WARN
                else -> GREEN
            }
            val card = cardShell(withAlpha(color, 120))
            val head = row()
            head.gravity = Gravity.CENTER_VERTICAL
            val dot = text("●", 13, color, true)
            head.addView(dot)
            val title = text(rec.title, 14, TEXT, true)
            title.setPadding(dp(8), 0, 0, 0)
            head.addView(title, hweight(1f))
            card.addView(head)
            val detail = text(rec.detail, 12, TEXT_DIM, false)
            detail.setPadding(0, dp(5), 0, 0)
            card.addView(detail)
            if (rec.packageName.isNotEmpty()) {
                card.setOnClickListener {
                    startActivity(
                        Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.parse("package:" + rec.packageName),
                        ),
                    )
                }
                val open = text("Открыть настройки →", 12, ACCENT_SOFT, true)
                open.setPadding(0, dp(7), 0, 0)
                card.addView(open)
            }
            body.addView(card, marginBottom(dp(8)))
        }

        body.addView(sectionTitle("Приложения по риску"))
        for (app in risky) {
            body.addView(privacyRow(app), marginBottom(dp(6)))
        }

        page.addView(scroll, vweight(1f))
        setDirectPage(page)
    }

    private fun privacyRow(app: AppInventory.AppEntry): View {
        val rowView = row()
        rowView.gravity = Gravity.CENTER_VERTICAL
        rowView.setPadding(dp(12), dp(10), dp(12), dp(10))
        rowView.background = round(CARD, dp(15), BORDER_SOFT)

        val icon = ImageView(this)
        app.icon?.let { icon.setImageDrawable(it) }
        rowView.addView(icon, LinearLayout.LayoutParams(dp(40), dp(40)))

        val mid = column()
        mid.setPadding(dp(11), 0, dp(8), 0)
        val titleRow = row()
        titleRow.gravity = Gravity.CENTER_VERTICAL
        val title = text(app.label, 15, TEXT, true)
        title.setSingleLine(true)
        title.ellipsize = TextUtils.TruncateAt.END
        titleRow.addView(title, hweight(1f))
        // install-source badge: the "левое приложение" marker
        val srcColor = if (app.system) TEXT_MUT else if (app.isSideloaded()) WARN else GREEN
        val badge = pillText(app.sourceLabel(), srcColor)
        titleRow.addView(badge, marginLeft(dp(6)))
        mid.addView(titleRow)
        var detail = "Риск " + app.risk + "/100 · " + permissionSummary(app.dangerous)
        if (app.grantedDangerous.isNotEmpty()) {
            detail += " · выдано: " + permissionSummary(app.grantedDangerous)
        }
        val sub = text(detail, 11, TEXT_MUT, false)
        sub.setSingleLine(false)
        sub.maxLines = 2
        mid.addView(sub)
        rowView.addView(mid, hweight(1f))

        val risk = pillText(app.risk.toString(), riskColor(app.risk))
        rowView.addView(risk)
        rowView.setOnClickListener {
            startActivity(
                Intent(
                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.parse("package:" + app.packageName),
                ),
            )
        }
        return rowView
    }

    private fun showXray() {
        val xray = XrayManager.get(this)
        val page = page()

        val hero = cardShell(if (xray.enabled()) ACCENT_DIM else BORDER_SOFT)
        hero.addView(text("Xray upstream", 20, TEXT, true))
        hero.addView(text("VLESS Reality · VMess · Trojan · Shadowsocks · Xray JSON", 12, TEXT_DIM, false), marginTop(dp(4)))
        val state = if (xray.active()) "активен" else if (xray.enabled()) "включён · нужен перезапуск" else "выключен"
        hero.addView(statusChip(state, if (xray.active()) GREEN else if (xray.enabled()) WARN else TEXT_MUT), marginTop(dp(10)))
        page.addView(hero, marginBottom(dp(10)))

        page.addView(
            switchCard(
                "Использовать Xray", "Разрешённый трафик будет уходить в выбранный outbound внутри одного VPN-слота",
                xray.enabled(),
                { v -> xray.setEnabled((v as Switch).isChecked) },
            ),
            marginBottom(dp(10)),
        )

        val name = input("Название профиля", xray.profileName(), 1)
        page.addView(name, marginBottom(dp(8)))
        val config = input("vless://… / vmess://… / trojan://… / ss://… или Xray JSON", xray.configText(), 8)
        page.addView(config, marginBottom(dp(8)))

        val actions = row()
        val save = primaryButton("Сохранить и проверить")
        val clear = secondaryButton("Очистить", RED)
        actions.addView(save, hweight(1f))
        actions.addView(clear, marginLeft(dp(8), hweight(1f)))
        page.addView(actions, marginBottom(dp(10)))

        save.setOnClickListener {
            val value = config.text.toString().trim()
            xray.setProfileName(name.text.toString().trim())
            xray.setConfigText(value)
            save.isEnabled = false
            Thread({
                var message: String
                var ok = false
                try {
                    if (value.isEmpty()) throw IllegalStateException("конфигурация пустая")
                    xray.validateConfig(value)
                    message = "Конфигурация валидна. Перезапустите защиту."
                    ok = true
                } catch (t: Throwable) {
                    message = "Ошибка Xray: " + t.message
                }
                val finalOk = ok
                val finalMessage = message
                handler.post {
                    save.isEnabled = true
                    Toast.makeText(this, finalMessage, Toast.LENGTH_LONG).show()
                    if (finalOk) showXray()
                }
            }, "xray-validate").start()
        }
        clear.setOnClickListener {
            xray.setConfigText("")
            xray.setProfileName("")
            xray.setEnabled(false)
            showXray()
        }

        page.addView(
            infoCard(
                "Состояние",
                "Xray core " + XrayManager.version() +
                    "\nInbound: 127.0.0.1 · случайный порт" +
                    "\nПосле изменения профиля перезапустите защиту. При ошибке Xray VPN завершается fail-closed, без скрытого direct fallback.",
            ),
        )
        setPage(page)
    }

    private fun showSettings() {
        val page = page()
        page.addView(
            switchCard(
                "Автозапуск защиты", "Запускать VPN после перезагрузки устройства",
                rules.startOnBoot(),
                { v -> rules.setStartOnBoot((v as Switch).isChecked) },
            ),
            marginBottom(dp(10)),
        )

        val gps = cardShell(BORDER_SOFT)
        gps.addView(text("GPS spoof", 16, TEXT, true))
        gps.addView(
            text(
                "Работает только если FreekTweak выбран как приложение mock location в настройках разработчика. Без root Android не позволяет незаметно подменять геопозицию.",
                11, TEXT_MUT, false,
            ),
            marginTop(dp(4)),
        )
        val lat = input("Широта · например 55.7558", "55.7558", 1)
        val lon = input("Долгота · например 37.6173", "37.6173", 1)
        gps.addView(lat, marginTop(dp(8)))
        gps.addView(lon, marginTop(dp(8)))
        val gpsActions = row()
        val gpsStart = primaryButton(if (LocationSpoofService.isRunning()) "Обновить точку" else "Включить spoof")
        val gpsStop = secondaryButton("Стоп", RED)
        gpsActions.addView(gpsStart, hweight(1f))
        gpsActions.addView(gpsStop, marginLeft(dp(8), hweight(1f)))
        gps.addView(gpsActions, marginTop(dp(8)))
        val devSettings = ghostButton("Настройки разработчика", ACCENT_SOFT)
        devSettings.setOnClickListener {
            startActivity(Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS))
        }
        gps.addView(devSettings, marginTop(dp(8)))
        gpsStart.setOnClickListener {
            try {
                if (checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(
                        arrayOf(
                            android.Manifest.permission.ACCESS_FINE_LOCATION,
                            android.Manifest.permission.ACCESS_COARSE_LOCATION,
                        ),
                        44,
                    )
                    Toast.makeText(this, "Разрешите геолокацию, затем нажмите включить ещё раз", Toast.LENGTH_LONG).show()
                    return@setOnClickListener
                }
                val la = lat.text.toString().trim().toDouble()
                val lo = lon.text.toString().trim().toDouble()
                val intent = Intent(this, LocationSpoofService::class.java)
                    .setAction(LocationSpoofService.ACTION_START)
                    .putExtra("lat", la)
                    .putExtra("lon", lo)
                startForegroundService(intent)
                Toast.makeText(this, "GPS spoof запускается. Выберите FreekTweak как mock location app.", Toast.LENGTH_LONG).show()
            } catch (e: Exception) {
                Toast.makeText(this, "Некорректные координаты", Toast.LENGTH_LONG).show()
            }
        }
        gpsStop.setOnClickListener {
            startService(Intent(this, LocationSpoofService::class.java).setAction(LocationSpoofService.ACTION_STOP))
        }
        page.addView(gps, marginBottom(dp(10)))

        val actionsCard = cardShell(BORDER_SOFT)
        actionsCard.addView(text("Система", 16, TEXT, true))
        val battery = secondaryButton("Оптимизация батареи", ACCENT_SOFT)
        battery.setOnClickListener {
            startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        }
        val clear = secondaryButton("Очистить журнал", WARN)
        clear.setOnClickListener {
            TrafficLog.clear()
            showNetwork()
        }
        actionsCard.addView(battery, marginTop(dp(10)))
        actionsCard.addView(clear, marginTop(dp(8)))
        page.addView(actionsCard, marginBottom(dp(10)))

        var version = "?"
        try {
            version = packageManager.getPackageInfo(packageName, 0).versionName ?: "?"
        } catch (_: Exception) {
        }
        page.addView(
            infoCard(
                "О сборке",
                "FreekTweak Android " + version +
                    "\nNative tunnel: hev-socks5-tunnel 2.20.0 + attribution patch" +
                    "\nXray core: " + XrayManager.version() +
                    "\nABI: arm64-v8a · armeabi-v7a · x86 · x86_64",
            ),
        )
        setPage(page)
    }

    private inner class AppAdapter(
        items: List<AppInventory.AppEntry>,
        private val privacy: Boolean,
    ) : ArrayAdapter<AppInventory.AppEntry>(this@MainActivity, 0, items) {

        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val app = getItem(position) ?: return View(context)
            val rowView = row()
            rowView.gravity = Gravity.CENTER_VERTICAL
            rowView.setPadding(dp(12), dp(10), dp(12), dp(10))
            rowView.background = round(CARD, dp(15), BORDER_SOFT)

            val icon = ImageView(this@MainActivity)
            app.icon?.let { icon.setImageDrawable(it) }
            rowView.addView(icon, LinearLayout.LayoutParams(dp(42), dp(42)))

            val mid = column()
            mid.setPadding(dp(11), 0, dp(8), 0)
            val title = text(app.label, 15, TEXT, true)
            title.setSingleLine(true)
            title.ellipsize = TextUtils.TruncateAt.END
            mid.addView(title)
            val detail = if (privacy) {
                "Риск " + app.risk + "/100 · " + permissionSummary(app.dangerous)
            } else {
                app.packageName + " · ↓" + TrafficLog.bytes(app.rx) + " ↑" + TrafficLog.bytes(app.tx)
            }
            val sub = text(detail, 11, TEXT_MUT, false)
            sub.setSingleLine(true)
            sub.ellipsize = TextUtils.TruncateAt.END
            mid.addView(sub)
            rowView.addView(mid, hweight(1f))

            if (privacy) {
                val risk = pillText(app.risk.toString(), riskColor(app.risk))
                rowView.addView(risk)
                val action = ghostButton("Открыть", ACCENT_SOFT)
                action.setOnClickListener {
                    startActivity(
                        Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.parse("package:" + app.packageName),
                        ),
                    )
                }
                rowView.addView(action, marginLeft(dp(7), LinearLayout.LayoutParams(dp(94), dp(40))))
            } else {
                val mode = rules.modeForUid(app.uid)
                val action = modeButton(mode)
                action.setOnClickListener {
                    val current = rules.modeForUid(app.uid)
                    val next = when (current) {
                        RulesStore.MODE_NEVER -> RulesStore.MODE_ALWAYS
                        RulesStore.MODE_ALWAYS -> RulesStore.MODE_WIFI
                        RulesStore.MODE_WIFI -> RulesStore.MODE_MOBILE
                        else -> RulesStore.MODE_NEVER
                    }
                    rules.setModeForUid(app.uid, next)
                    action.text = RulesStore.modeTitle(next)
                    styleModeButton(action, next)
                }
                val btns = column()
                btns.addView(action, LinearLayout.LayoutParams(dp(96), dp(36)))
                val route = ghostButton(RulesStore.routeTitle(rules.routeForUid(app.uid)), VIOLET)
                route.setOnClickListener {
                    val cur = rules.routeForUid(app.uid)
                    val next = when (cur) {
                        RulesStore.ROUTE_AUTO -> RulesStore.ROUTE_XRAY
                        RulesStore.ROUTE_XRAY -> RulesStore.ROUTE_DIRECT
                        else -> RulesStore.ROUTE_AUTO
                    }
                    rules.setRouteForUid(app.uid, next)
                    route.text = RulesStore.routeTitle(next)
                }
                val rp = LinearLayout.LayoutParams(dp(96), dp(32))
                rp.topMargin = dp(5)
                btns.addView(route, rp)
                rowView.addView(btns)
            }
            return rowView
        }
    }

    private fun permissionSummary(dangerous: List<String>): String {
        if (dangerous.isEmpty()) return "критичных разрешений нет"
        val count = minOf(3, dangerous.size)
        val out = StringBuilder()
        for (i in 0 until count) {
            if (i > 0) out.append(", ")
            out.append(dangerous[i])
        }
        if (dangerous.size > count) out.append(" +").append(dangerous.size - count)
        return out.toString()
    }

    private fun riskColor(risk: Int): Int {
        if (risk >= 70) return RED
        if (risk >= 35) return WARN
        return GREEN
    }

    private fun eventView(e: TrafficLog.Event): View {
        val item = column()
        item.setPadding(dp(12), dp(9), dp(12), dp(9))
        item.background = round(CARD, dp(13), BORDER_SOFT)

        val first = row()
        first.gravity = Gravity.CENTER_VERTICAL
        val color = if ("БЛОК" == e.action || "ОШИБКА" == e.action) RED else if ("XRAY" == e.action) VIOLET else GREEN
        first.addView(pillText(e.proto, color))
        val target = text(e.target.ifEmpty { "local" }, 12, TEXT, true)
        target.setSingleLine(true)
        target.ellipsize = TextUtils.TruncateAt.END
        target.setPadding(dp(8), 0, 0, 0)
        first.addView(target, hweight(1f))
        first.addView(pillText(e.action, color), marginLeft(dp(6)))
        item.addView(first)

        val bottom = e.app + if (e.detail.isEmpty()) "" else " · " + e.detail
        val sub = text(bottom, 11, TEXT_MUT, false)
        sub.setSingleLine(true)
        sub.ellipsize = TextUtils.TruncateAt.END
        sub.setPadding(0, dp(4), 0, 0)
        item.addView(sub)
        return item
    }

    private fun metric(label: String, value: String, color: Int): View {
        val m = column()
        m.setPadding(dp(9), dp(8), dp(9), dp(8))
        m.background = round(CARD_2, dp(13), BORDER_SOFT)
        val v = text(value, 14, color, true)
        v.setSingleLine(true)
        m.addView(v)
        m.addView(text(label, 10, TEXT_MUT, false))
        return m
    }

    private fun infoCard(title: String, body: String): LinearLayout {
        val c = cardShell(BORDER_SOFT)
        c.addView(text(title, 16, TEXT, true))
        val b = text(body, 12, TEXT_DIM, false)
        b.setPadding(0, dp(5), 0, 0)
        c.addView(b)
        return c
    }

    private fun cardShell(borderColor: Int): LinearLayout {
        val c = column()
        c.setPadding(dp(14), dp(13), dp(14), dp(13))
        c.background = cardBackground(borderColor)
        return c
    }

    private fun sectionTitle(value: String): TextView {
        val t = text(value, 15, TEXT, true)
        t.setPadding(dp(3), dp(2), 0, dp(7))
        return t
    }

    private fun switchCard(
        title: String,
        subtitle: String,
        checked: Boolean,
        listener: View.OnClickListener,
        accent: Int = ACCENT,
    ): View {
        val card = row()
        card.gravity = Gravity.CENTER_VERTICAL
        card.setPadding(dp(14), dp(10), dp(12), dp(10))
        card.background = round(CARD, dp(16), BORDER_SOFT)
        val mid = column()
        mid.addView(text(title, 14, TEXT, true))
        val sub = text(subtitle, 11, TEXT_MUT, false)
        sub.setPadding(0, dp(3), 0, 0)
        mid.addView(sub)
        card.addView(mid, hweight(1f))
        val s = Switch(this)
        s.isChecked = checked
        tintSwitch(s, accent)
        s.setOnClickListener(listener)
        card.addView(s)
        return card
    }

    private fun tintSwitch(s: Switch, accent: Int) {
        val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
        s.thumbTintList = ColorStateList(states, intArrayOf(accent, TEXT_MUT))
        s.trackTintList = ColorStateList(states, intArrayOf(withAlpha(accent, 105), SWITCH_OFF))
    }

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color))

    private fun input(hint: String, value: String, lines: Int): EditText {
        val e = EditText(this)
        e.hint = hint
        e.setText(value)
        e.setTextColor(TEXT)
        e.setHintTextColor(TEXT_MUT)
        e.background = round(CARD, dp(15), BORDER_SOFT)
        e.setPadding(dp(13), dp(10), dp(13), dp(10))
        e.setTextSize(13f)
        e.typeface = font()
        e.minLines = lines
        e.maxLines = maxOf(lines, 12)
        e.gravity = Gravity.TOP
        e.isVerticalScrollBarEnabled = true
        return e
    }

    private fun styledList(): ListView {
        val list = ListView(this)
        list.divider = null
        list.dividerHeight = dp(8)
        list.clipToPadding = false
        list.setPadding(0, dp(2), 0, dp(12))
        return list
    }

    private fun pillText(value: String, color: Int): TextView {
        val t = text(value, 10, color, true)
        t.gravity = Gravity.CENTER
        t.setPadding(dp(7), dp(3), dp(7), dp(3))
        t.background = round(withAlpha(color, 25), dp(10), withAlpha(color, 90))
        return t
    }

    private fun statusChip(value: String, color: Int): TextView {
        val t = pillText(value, color)
        t.textSize = 11f
        return t
    }

    private fun primaryButton(value: String): Button {
        val b = buttonBase(value, Color.WHITE)
        b.background = gradient(ACCENT_SOFT, ACCENT, dp(14))
        return b
    }

    private fun secondaryButton(value: String, color: Int): Button {
        val b = buttonBase(value, color)
        b.background = round(CARD_2, dp(14), withAlpha(color, 100))
        return b
    }

    private fun ghostButton(value: String, color: Int): Button {
        val b = buttonBase(value, color)
        b.setTextSize(11f)
        b.background = round(ELEV, dp(12), BORDER_SOFT)
        return b
    }

    private fun modeButton(mode: String): Button {
        val b = buttonBase(RulesStore.modeTitle(mode), TEXT_DIM)
        b.setTextSize(11f)
        styleModeButton(b, mode)
        return b
    }

    private fun styleModeButton(b: Button, mode: String) {
        val color = when (mode) {
            RulesStore.MODE_NEVER -> TEXT_DIM
            RulesStore.MODE_ALWAYS -> RED
            RulesStore.MODE_WIFI -> CYAN
            else -> WARN
        }
        b.setTextColor(color)
        b.background = round(ELEV, dp(12), withAlpha(color, 100))
    }

    private fun buttonBase(value: String, color: Int): Button {
        val b = Button(this)
        b.text = value
        b.isAllCaps = false
        b.setTextColor(color)
        b.setTextSize(13f)
        b.setTypeface(font(), Typeface.BOLD)
        b.minHeight = 0
        b.minimumHeight = 0
        b.setPadding(dp(8), dp(8), dp(8), dp(8))
        return b
    }

    private fun setDirectPage(page: LinearLayout) {
        content.removeAllViews()
        content.addView(page)
    }

    private fun setPage(page: LinearLayout) {
        content.removeAllViews()
        val scroll = ScrollView(this)
        scroll.clipToPadding = false
        scroll.addView(page)
        content.addView(scroll)
    }

    private fun page(): LinearLayout {
        val l = column()
        l.setPadding(dp(12), dp(4), dp(12), dp(14))
        return l
    }

    private fun column(): LinearLayout {
        val l = LinearLayout(this)
        l.orientation = LinearLayout.VERTICAL
        return l
    }

    private fun row(): LinearLayout {
        val l = LinearLayout(this)
        l.orientation = LinearLayout.HORIZONTAL
        return l
    }

    private fun font(): Typeface {
        uiFont?.let { return it }
        val loaded = try {
            resources.getFont(R.font.manrope)
        } catch (_: Exception) {
            Typeface.DEFAULT
        }
        uiFont = loaded
        return loaded
    }

    private fun text(value: String, sp: Int, color: Int, bold: Boolean): TextView {
        val t = TextView(this)
        t.text = value
        t.setTextSize(sp.toFloat())
        t.setTextColor(color)
        t.setTypeface(font(), if (bold) Typeface.BOLD else Typeface.NORMAL)
        return t
    }

    private fun backgroundGradient(): GradientDrawable =
        GradientDrawable(
            GradientDrawable.Orientation.TOP_BOTTOM,
            intArrayOf(Color.rgb(10, 15, 26), BG_2, BG),
        )

    private fun cardBackground(borderColor: Int): GradientDrawable {
        val g = GradientDrawable(
            GradientDrawable.Orientation.TL_BR,
            intArrayOf(CARD, Color.rgb(17, 23, 38)),
        )
        g.cornerRadius = dp(18).toFloat()
        g.setStroke(maxOf(1, dp(1) / 2), borderColor)
        return g
    }

    private fun round(color: Int, radius: Int, border: Int): GradientDrawable {
        val g = GradientDrawable()
        g.setColor(color)
        g.cornerRadius = radius.toFloat()
        g.setStroke(maxOf(1, dp(1) / 2), border)
        return g
    }

    private fun gradient(start: Int, end: Int, radius: Int): GradientDrawable {
        val g = GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(start, end))
        g.cornerRadius = radius.toFloat()
        return g
    }

    private fun hweight(w: Float) = LinearLayout.LayoutParams(0, -2, w)

    private fun vweight(w: Float) = LinearLayout.LayoutParams(-1, 0, w)

    private fun marginTop(top: Int): LinearLayout.LayoutParams {
        val lp = LinearLayout.LayoutParams(-1, -2)
        lp.topMargin = top
        return lp
    }

    private fun marginBottom(bottom: Int): LinearLayout.LayoutParams {
        val lp = LinearLayout.LayoutParams(-1, -2)
        lp.bottomMargin = bottom
        return lp
    }

    private fun marginLeft(left: Int): LinearLayout.LayoutParams {
        val lp = LinearLayout.LayoutParams(-2, -2)
        lp.leftMargin = left
        return lp
    }

    private fun marginLeft(left: Int, base: LinearLayout.LayoutParams): LinearLayout.LayoutParams {
        base.leftMargin = left
        return base
    }

    private fun statusBarHeight(): Int {
        val id = resources.getIdentifier("status_bar_height", "dimen", "android")
        return if (id > 0) resources.getDimensionPixelSize(id) else dp(24)
    }

    private fun navigationBarHeight(): Int {
        val id = resources.getIdentifier("navigation_bar_height", "dimen", "android")
        return if (id > 0) resources.getDimensionPixelSize(id) else dp(16)
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    companion object {
        private const val REQ_VPN = 10

        private val BG = Color.rgb(7, 11, 18)
        private val BG_2 = Color.rgb(12, 16, 27)
        private val CARD = Color.rgb(21, 28, 44)
        private val CARD_2 = Color.rgb(28, 37, 56)
        private val ELEV = Color.rgb(19, 25, 41)
        private val BORDER = Color.rgb(38, 49, 73)
        private val BORDER_SOFT = Color.rgb(29, 38, 58)
        private val TEXT = Color.rgb(238, 243, 251)
        private val TEXT_DIM = Color.rgb(154, 167, 194)
        private val TEXT_MUT = Color.rgb(108, 122, 150)
        private val ACCENT = Color.rgb(91, 140, 255)
        private val ACCENT_SOFT = Color.rgb(116, 159, 255)
        private val ACCENT_DIM = Color.rgb(43, 76, 158)
        private val CYAN = Color.rgb(34, 211, 238)
        private val VIOLET = Color.rgb(154, 107, 255)
        private val GREEN = Color.rgb(61, 224, 161)
        private val RED = Color.rgb(255, 93, 108)
        private val WARN = Color.rgb(255, 181, 69)
        private val PINK = Color.rgb(230, 95, 168)
        private val SWITCH_OFF = Color.rgb(42, 52, 72)
    }
}
