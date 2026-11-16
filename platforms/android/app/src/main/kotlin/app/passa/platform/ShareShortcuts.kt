package app.passa.platform

import android.content.Context
import android.content.Intent
import androidx.core.content.edit
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import app.passa.MainActivity
import app.passa.R
import app.passa.core.DeviceType
import app.passa.logic.DeviceItem

/**
 * Direct share targets for the devices this phone sends to most (design
 * canvas: "Android: share target"): one tap in Android's share sheet starts
 * sending to that device. Android badges them with Passa's icon. The share
 * target is declared in res/xml/shortcuts.xml.
 *
 * Kept in the app's preferences: how often each device was sent to, with
 * its last name and type, to rebuild the shortcuts.
 */
class ShareShortcuts(private val context: Context) {
    private val prefs = context.getSharedPreferences("shortcuts", Context.MODE_PRIVATE)

    private data class Entry(val id: String, val count: Int, val type: DeviceType, val name: String)

    /** Files were sent to [device]: count it, and refresh the shortcuts. */
    fun sentTo(device: DeviceItem) {
        val count = (entries().firstOrNull { it.id == device.id }?.count ?: 0) + 1
        prefs.edit { putString(device.id, "$count|${device.type.name}|${device.name}") }
        publish()
        ShortcutManagerCompat.reportShortcutUsed(context, device.id)
    }

    /**
     * A send to [device] ended: keep its shortcut's name up to date (a
     * device found by address is named by its first transfer).
     */
    fun update(device: DeviceItem) {
        val entry = entries().firstOrNull { it.id == device.id } ?: return
        if (entry.name != device.name || entry.type != device.type) {
            prefs.edit { putString(device.id, "${entry.count}|${device.type.name}|${device.name}") }
            publish()
        }
    }

    /** The name on a device's shortcut, for when the device isn't nearby. */
    fun name(deviceId: String): String? = entries().firstOrNull { it.id == deviceId }?.name

    /** A blocked device doesn't get a shortcut. */
    fun remove(deviceId: String) {
        prefs.edit { remove(deviceId) }
        ShortcutManagerCompat.removeLongLivedShortcuts(context, listOf(deviceId))
        publish()
    }

    private fun entries(): List<Entry> = prefs.all.mapNotNull { (id, value) ->
        val parts = (value as? String)?.split('|', limit = 3) ?: return@mapNotNull null
        if (parts.size < 3) return@mapNotNull null
        val type = DeviceType.entries.firstOrNull { it.name == parts[1] } ?: DeviceType.UNSPECIFIED
        Entry(id, parts[0].toIntOrNull() ?: 0, type, parts[2])
    }

    private fun publish() {
        val max = minOf(MAX_SHORTCUTS, ShortcutManagerCompat.getMaxShortcutCountPerActivity(context))
        val top = entries().sortedByDescending { it.count }.take(max)
        val shortcuts = top.mapIndexed { rank, entry ->
            ShortcutInfoCompat.Builder(context, entry.id)
                .setShortLabel(entry.name)
                .setLongLabel("Send to ${entry.name}")
                .setIcon(IconCompat.createWithResource(context, icon(entry.type)))
                // From the launcher's long-press menu, it just opens Passa.
                .setIntent(Intent(context, MainActivity::class.java).setAction(Intent.ACTION_MAIN))
                .setCategories(setOf(CATEGORY))
                .setLongLived(true)
                .setRank(rank)
                .build()
        }
        try {
            ShortcutManagerCompat.setDynamicShortcuts(context, shortcuts)
        } catch (e: IllegalStateException) {
            // Rate-limited while in the background: the next send tries again.
        }
    }

    private fun icon(type: DeviceType): Int = when (type) {
        DeviceType.PHONE -> R.drawable.shortcut_phone
        DeviceType.TABLET -> R.drawable.shortcut_tablet
        DeviceType.LAPTOP -> R.drawable.shortcut_laptop
        DeviceType.DESKTOP -> R.drawable.shortcut_desktop
        else -> R.drawable.shortcut_device
    }

    companion object {
        /** Matches the share target in res/xml/shortcuts.xml. */
        const val CATEGORY = "app.passa.category.SEND_TO_DEVICE"

        /** The share sheet shows a row of four. */
        private const val MAX_SHORTCUTS = 4
    }
}
