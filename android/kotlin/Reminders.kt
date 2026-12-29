package com.usesandstone.sandstone

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.FileObserver
import java.io.File

/**
 * Says reminders at their time, also when Sandstone is closed. The app writes what comes next into the file `reminders`,
 * and this keeps one alarm, for the first of them. It never opens the notes: what is ticked here goes into the file
 * `ticked`, which the app reads when it is opened.
 */
class Reminders : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val id = intent.getStringExtra(ID)
        when (intent.action) {
            DONE -> if (id != null) {
                File(ctx.filesDir, "ticked").appendText("$id\t${System.currentTimeMillis() / 1000}\n")
                again(ctx) { it.filterNot { x -> x.id == id } }
                manager(ctx).cancel(id, 0)
            }
            HOUR -> if (id != null) {
                val at = System.currentTimeMillis() + 3_600_000
                val x = Due(at, id, intent.getStringExtra(TITLE) ?: "", intent.getStringExtra(BODY) ?: "")
                again(ctx) { it.filterNot { y -> y.id == id } + x }
                manager(ctx).cancel(id, 0)
            }
        }
        next(ctx)
    }

    companion object {
        const val FIRE = "com.usesandstone.sandstone.FIRE"
        const val DONE = "com.usesandstone.sandstone.DONE"
        const val HOUR = "com.usesandstone.sandstone.HOUR"
        private const val ID = "id"
        private const val TITLE = "title"
        private const val BODY = "body"
        private const val CHANNEL = "reminders"

        private fun manager(ctx: Context) = ctx.getSystemService(NotificationManager::class.java)
        private fun kept(ctx: Context) = ctx.getSharedPreferences("reminders", Context.MODE_PRIVATE)
        private fun read(f: File) = try { f.readText() } catch (e: java.io.IOException) { "" }

        /** Those to be said once more, an hour after somebody asked for that. */
        private fun again(ctx: Context, f: (List<Due>) -> List<Due>): List<Due> {
            val had = Plan.kept(kept(ctx).getString("again", "") ?: "")
            val now = f(had)
            if (now != had) kept(ctx).edit().putString("again", Plan.keep(now)).commit()
            return now
        }

        /** Says what is due and sets the alarm for the one after that. */
        @Synchronized
        fun next(ctx: Context) {
            val now = System.currentTimeMillis()
            // On the first day nothing from before is said. A clock that was set back doesn't hold anything up.
            val last = kept(ctx).getLong("last", now).coerceAtMost(now)
            val all = Plan.read(read(File(ctx.filesDir, "reminders"))) + again(ctx) { it.filter { x -> x.at > last } }
            val (due, next) = Plan.split(all, last, now)
            due.forEach { say(ctx, it) }
            kept(ctx).edit().putLong("last", now).commit()
            val alarms = ctx.getSystemService(AlarmManager::class.java)
            val fire = PendingIntent.getBroadcast(ctx, 0, Intent(ctx, Reminders::class.java).setAction(FIRE), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            when {
                next == null -> alarms.cancel(fire)
                Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms() -> alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, fire)
                else -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, fire)
            }
        }

        private fun say(ctx: Context, x: Due) {
            val m = manager(ctx)
            m.createNotificationChannel(NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH))
            // Rune reads these, and tells the app which one was pressed.
            val open = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)?.apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                putExtra("dev.rune.notify.NOTIFICATION_ID", x.id)
                putExtra("dev.rune.notify.NOTIFICATION_NONCE", "r${x.at}")
            }
            fun press(what: String) = PendingIntent.getBroadcast(ctx, x.id.hashCode(),
                Intent(ctx, Reminders::class.java).setAction(what).putExtra(ID, x.id).putExtra(TITLE, x.title).putExtra(BODY, x.body),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            val b = Notification.Builder(ctx, CHANNEL).setContentTitle(x.title).setContentText(x.body).setStyle(Notification.BigTextStyle().bigText(x.body))
                .setSmallIcon(ctx.resources.getIdentifier("reminder", "drawable", ctx.packageName)).setAutoCancel(true)
                .setCategory(Notification.CATEGORY_REMINDER).setWhen(x.at).setShowWhen(true)
            if (open != null) b.setContentIntent(PendingIntent.getActivity(ctx, x.id.hashCode(), open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE))
            if (x.id.startsWith("task.")) {
                b.addAction(Notification.Action.Builder(null, "Done", press(DONE)).build())
                b.addAction(Notification.Action.Builder(null, "In an hour", press(HOUR)).build())
            }
            m.notify(x.id, 0, b.build())
        }
    }
}

/** Starts with the app, and hears it when the app has written what comes next. */
class Watch : ContentProvider() {
    private var seen: FileObserver? = null

    override fun onCreate(): Boolean {
        val ctx = context ?: return false
        @Suppress("DEPRECATION") // The one that takes a File needs Android 10.
        seen = object : FileObserver(ctx.filesDir.path, MOVED_TO) {
            override fun onEvent(event: Int, path: String?) {
                if (path == "reminders") Reminders.next(ctx)
                if (path == "call") dial(ctx)
            }
        }.also { it.startWatching() }
        return true
    }

    /** Opens the phone's dialler with a number in it. Whoever holds the phone presses the button to call. */
    private fun dial(ctx: Context) {
        val file = File(ctx.filesDir, "call")
        val number = runCatching { file.readText().trim() }.getOrNull() ?: return
        file.delete()
        if (number.isEmpty()) return
        val go = Intent(Intent.ACTION_DIAL, Uri.fromParts("tel", number, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching { ctx.startActivity(go) }
    }

    override fun query(uri: Uri, a: Array<String>?, b: String?, c: Array<String>?, d: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, v: ContentValues?): Uri? = null
    override fun delete(uri: Uri, a: String?, b: Array<String>?): Int = 0
    override fun update(uri: Uri, v: ContentValues?, a: String?, b: Array<String>?): Int = 0
}
