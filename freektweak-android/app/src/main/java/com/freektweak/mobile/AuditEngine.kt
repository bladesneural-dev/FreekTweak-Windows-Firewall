package com.freektweak.mobile

import android.app.AppOpsManager
import android.app.admin.DevicePolicyManager
import android.content.ComponentName
import android.content.Context
import android.os.PowerManager
import android.provider.Settings

/**
 * No-root security audit: everything that can be inspected about installed
 * apps and their effective privileges without system access. Combines the
 * permission inventory with the special-access states Android exposes
 * (accessibility services, notification listeners, device admins, usage
 * access, battery-exemption, overlay, install-unknown-apps) and distills it
 * into per-app verdicts plus a prioritized recommendation list.
 */
object AuditEngine {

    /** One actionable finding, ordered by severity. */
    class Recommendation(
        val severity: Int,
        val title: String,
        val detail: String,
        /** package the user should inspect, or "" when global */
        val packageName: String,
    ) : Comparable<Recommendation> {
        companion object {
            const val HIGH = 3
            const val MEDIUM = 2
            const val LOW = 1
        }

        override fun compareTo(other: Recommendation): Int = other.severity.compareTo(severity)
    }

    /** Full audit result: per-app entries enriched with source/verdict data,
     *  plus the device-wide recommendations. */
    class Report(
        val apps: List<AppInventory.AppEntry>,
        val recommendations: List<Recommendation>,
        val sideloaded: Int,
        val highRisk: Int,
        val specialAccess: Int,
    )

    /** Special-access privilege snapshot, shared by all app analysis. */
    private class SpecialAccess {
        val accessibility = HashSet<String>()   // pkgs with enabled accessibility service
        val notifListeners = HashSet<String>()  // pkgs reading notifications
        val deviceAdmins = HashSet<String>()    // active device admin pkgs
        val usageAccess = HashSet<String>()     // pkgs with usage-stats access
        val batteryExempt = HashSet<String>()   // pkgs ignoring battery optimizations
    }

    fun analyze(context: Context, inventory: List<AppInventory.AppEntry>): Report {
        val special = collectSpecialAccess(context)
        val recs = ArrayList<Recommendation>()
        var sideloaded = 0
        var highRisk = 0
        var specialCount = 0

        for (app in inventory) {
            if (app.system) continue // vendor firmware is out of scope for "левое"

            val side = app.isSideloaded()
            if (side) sideloaded++
            if (app.risk >= 70) highRisk++

            val accessibility = special.accessibility.contains(app.packageName)
            val notifListener = special.notifListeners.contains(app.packageName)
            val deviceAdmin = special.deviceAdmins.contains(app.packageName)
            val usage = special.usageAccess.contains(app.packageName)
            val battery = special.batteryExempt.contains(app.packageName)
            val overlay = app.hasPermission("android.permission.SYSTEM_ALERT_WINDOW") &&
                canDrawOverlays(context, app.packageName, app.uid)
            val installPackages = app.hasPermission("android.permission.REQUEST_INSTALL_PACKAGES")
            val bgLocation = app.grantedDangerous.contains("ACCESS_BACKGROUND_LOCATION") ||
                app.hasPermission("android.permission.ACCESS_BACKGROUND_LOCATION")
            val sms = app.grantedDangerous.contains("READ_SMS")

            val specialFlags = (if (accessibility) 1 else 0) + (if (notifListener) 1 else 0) +
                (if (deviceAdmin) 1 else 0) + (if (usage) 1 else 0)
            if (specialFlags > 0) specialCount++

            // ---- high severity: powerful access in unusual places ---------
            if (accessibility) {
                recs.add(
                    Recommendation(
                        Recommendation.HIGH,
                        "Спецвозможности: " + app.label,
                        "Приложение имеет доступ к спецвозможностям — видит содержимое экранов и может " +
                            "нажимать за вас. Это самый мощный доступ без root; оставляйте только тем, " +
                            "кому доверяете полностью." + (if (side) " Приложение установлено не из Play Store!" else ""),
                        app.packageName,
                    ),
                )
            }
            if (deviceAdmin) {
                recs.add(
                    Recommendation(
                        Recommendation.HIGH,
                        "Администратор устройства: " + app.label,
                        "Может блокировать экран, стирать данные и менять политики. Проверьте, что это " +
                            "осознанно установленный корпоративный или защитный инструмент.",
                        app.packageName,
                    ),
                )
            }
            if (notifListener) {
                recs.add(
                    Recommendation(
                        Recommendation.HIGH,
                        "Читает уведомления: " + app.label,
                        "Видит текст всех уведомлений, включая коды из SMS и мессенджеров.",
                        app.packageName,
                    ),
                )
            }
            if (side && (sms || installPackages)) {
                recs.add(
                    Recommendation(
                        Recommendation.HIGH,
                        "Стороннее приложение с опасными правами: " + app.label,
                        "Установлено не из Play Store и " + (if (sms) "имеет доступ к SMS" else "может ставить другие приложения") +
                            ". Классическое сочетание для малвари — проверьте происхождение.",
                        app.packageName,
                    ),
                )
            }
            if (side && accessibility) {
                // already covered above with stronger wording
            }

            // ---- medium ---------------------------------------------------
            if (overlay) {
                recs.add(
                    Recommendation(
                        Recommendation.MEDIUM,
                        "Показ поверх других окон: " + app.label,
                        "Может рисовать поверх других приложений — техника перехвата ввода (overlay-атаки) " +
                            "и скрытой рекламы. Нужно лишь немногим утилитам.",
                        app.packageName,
                    ),
                )
            }
            if (installPackages && !side) {
                recs.add(
                    Recommendation(
                        Recommendation.MEDIUM,
                        "Может устанавливать приложения: " + app.label,
                        "Имеет право REQUEST_INSTALL_PACKAGES. Убедитесь, что это магазин или файловый " +
                            "менеджер, которому вы доверяете.",
                        app.packageName,
                    ),
                )
            }
            if (bgLocation) {
                recs.add(
                    Recommendation(
                        Recommendation.MEDIUM,
                        "Геолокация в фоне: " + app.label,
                        "Запрашивает доступ к местоположению в фоне. Если это не навигатор/трекер — " +
                            "стоит ограничить до «только при использовании».",
                        app.packageName,
                    ),
                )
            }
            if (usage) {
                recs.add(
                    Recommendation(
                        Recommendation.MEDIUM,
                        "Доступ к статистике использования: " + app.label,
                        "Видит, какие приложения и когда вы открываете — полная картина привычек.",
                        app.packageName,
                    ),
                )
            }
            if (side && app.risk >= 35 && app.risk < 70) {
                recs.add(
                    Recommendation(
                        Recommendation.MEDIUM,
                        "Стороннее приложение: " + app.label,
                        "Установлено не из Play Store, риск " + app.risk + "/100. Проверьте источник " +
                            "и заберите лишние разрешения.",
                        app.packageName,
                    ),
                )
            }

            // ---- low ------------------------------------------------------
            if (battery && specialFlags == 0 && !side) {
                recs.add(
                    Recommendation(
                        Recommendation.LOW,
                        "Игнорирует оптимизацию батареи: " + app.label,
                        "Работает в фоне без ограничений — расход и фоновая активность.",
                        app.packageName,
                    ),
                )
            }
        }

        // global recommendations
        if (sideloaded == 0) {
            recs.add(
                Recommendation(
                    Recommendation.LOW,
                    "Сторонних приложений не найдено",
                    "Все приложения с доступом в интернет установлены из Play Store или системные — " +
                        "это хорошая базовая гигиена.",
                    "",
                ),
            )
        }

        recs.sort()
        return Report(inventory, recs, sideloaded, highRisk, specialCount)
    }

    private fun collectSpecialAccess(context: Context): SpecialAccess {
        val out = SpecialAccess()

        // Accessibility services: enabled list lives in Settings.Secure as
        // flattened ComponentNames — readable without any permission.
        val acc = Settings.Secure.getString(
            context.contentResolver,
            Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
        )
        for (cn in flatten(acc)) out.accessibility.add(cn.packageName)

        // Notification listeners, same mechanism.
        val nl = Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners")
        for (cn in flatten(nl)) out.notifListeners.add(cn.packageName)

        // Active device admins.
        try {
            val dpm = context.getSystemService(Context.DEVICE_POLICY_SERVICE) as? DevicePolicyManager
            val admins = dpm?.activeAdmins
            if (admins != null) for (cn in admins) out.deviceAdmins.add(cn.packageName)
        } catch (_: Throwable) {
        }

        // Usage access: AppOps per package — probe every installed package.
        val aom = context.getSystemService(Context.APP_OPS_SERVICE) as? AppOpsManager
        val power = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
        val pm = context.packageManager
        for (pi in pm.getInstalledPackages(0)) {
            val pkg = pi.packageName ?: continue
            val uid = pi.applicationInfo?.uid ?: continue
            try {
                val mode = aom?.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, uid, pkg)
                if (mode == AppOpsManager.MODE_ALLOWED) out.usageAccess.add(pkg)
            } catch (_: Throwable) {
            }
            try {
                if (power != null && power.isIgnoringBatteryOptimizations(pkg)) out.batteryExempt.add(pkg)
            } catch (_: Throwable) {
            }
        }
        return out
    }

    private fun canDrawOverlays(context: Context, pkg: String, uid: Int): Boolean {
        return try {
            val aom = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
            val mode = aom.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_SYSTEM_ALERT_WINDOW, uid, pkg)
            mode == AppOpsManager.MODE_ALLOWED
        } catch (_: Throwable) {
            false
        }
    }

    private fun flatten(value: String?): List<ComponentName> {
        val out = ArrayList<ComponentName>()
        if (value.isNullOrEmpty()) return out
        for (entry in value.split(":")) {
            val cn = ComponentName.unflattenFromString(entry)
            if (cn != null) out.add(cn)
        }
        return out
    }
}
