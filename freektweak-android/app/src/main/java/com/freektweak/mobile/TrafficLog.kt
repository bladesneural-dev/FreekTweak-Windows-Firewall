package com.freektweak.mobile

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

object TrafficLog {
    class Event(
        val app: String,
        val proto: String,
        val target: String,
        val action: String,
        val detail: String,
    ) {
        val time: Long = System.currentTimeMillis()

        fun line(): String {
            val t = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date(time))
            val suffix = if (detail.isEmpty()) "" else " · $detail"
            return "$t  $action  $app  $proto  $target$suffix"
        }
    }

    fun interface Listener {
        fun changed()
    }

    private val events = ArrayList<Event>()
    private val listeners = CopyOnWriteArrayList<Listener>()
    private val down = AtomicLong()
    private val up = AtomicLong()
    private val active = AtomicInteger()

    @Synchronized
    fun log(app: String, proto: String, target: String, action: String, detail: String?) {
        events.add(0, Event(app, proto, target, action, detail ?: ""))
        if (events.size > 350) events.removeAt(events.size - 1)
        notifyChanged()
    }

    @Synchronized
    fun snapshot(): List<Event> = ArrayList(events)

    @Synchronized
    fun clear() {
        events.clear()
        notifyChanged()
    }

    fun addDown(n: Long) {
        down.addAndGet(n)
    }

    fun addUp(n: Long) {
        up.addAndGet(n)
    }

    fun downBytes() = down.get()
    fun upBytes() = up.get()
    fun active() = active.get()

    fun connectionOpen() {
        active.incrementAndGet()
        notifyChanged()
    }

    fun connectionClose() {
        active.decrementAndGet()
        notifyChanged()
    }

    fun addListener(l: Listener) {
        listeners.addIfAbsent(l)
    }

    fun removeListener(l: Listener) {
        listeners.remove(l)
    }

    private fun notifyChanged() {
        for (l in listeners) l.changed()
    }

    fun bytes(v: Long): String {
        if (v < 1024) return "$v Б"
        if (v < 1024 * 1024) return String.format(Locale.US, "%.1f КБ", v / 1024.0)
        if (v < 1024L * 1024 * 1024) return String.format(Locale.US, "%.1f МБ", v / 1048576.0)
        return String.format(Locale.US, "%.2f ГБ", v / 1073741824.0)
    }
}
