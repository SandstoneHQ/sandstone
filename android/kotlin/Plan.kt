package com.usesandstone.sandstone

import java.util.Calendar
import java.util.TimeZone

/** One that is to come: when, in milliseconds, its name, and its words. */
data class Due(val at: Long, val id: String, val title: String, val body: String)

/** What the file with reminders says. Nothing of Android is in here, so it is tested on a computer: `tools/reminders`. */
object Plan {
    /** A line for each: the day since 1970, the minute of that day on the wall, the name, the title, more words. */
    fun read(text: String, zone: TimeZone = TimeZone.getDefault()): List<Due> = text.lines().mapNotNull { line ->
        val p = line.split('\t')
        val day = p.getOrNull(0)?.toLongOrNull()
        val minute = p.getOrNull(1)?.toIntOrNull()
        if (p.size != 5 || day == null || minute == null) null else Due(wall(day, minute, zone), p[2], p[3], p[4])
    }

    private fun wall(day: Long, minute: Int, zone: TimeZone): Long {
        val utc = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply { timeInMillis = day * 86_400_000 }
        return Calendar.getInstance(zone).apply {
            clear()
            set(utc.get(Calendar.YEAR), utc.get(Calendar.MONTH), utc.get(Calendar.DAY_OF_MONTH), minute / 60, minute % 60, 0)
        }.timeInMillis
    }

    /** Those to say now, and when the next one is. What is more than a day late isn't said: the phone was off. */
    fun split(all: List<Due>, last: Long, now: Long): Pair<List<Due>, Long?> =
        Pair(all.filter { it.at > last && it.at <= now && now - it.at < 86_400_000 }.distinctBy { it.id }, all.map { it.at }.filter { it > now }.minOrNull())

    fun keep(all: List<Due>) = all.joinToString("\n") { "${it.at}\t${it.id}\t${it.title}\t${it.body}" }

    fun kept(text: String): List<Due> = text.lines().mapNotNull { line ->
        val p = line.split('\t')
        val at = p.getOrNull(0)?.toLongOrNull()
        if (p.size != 4 || at == null) null else Due(at, p[1], p[2], p[3])
    }
}
