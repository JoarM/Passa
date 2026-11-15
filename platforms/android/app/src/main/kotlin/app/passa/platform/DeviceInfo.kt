package app.passa.platform

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.os.Build
import android.provider.Settings
import app.passa.core.DeviceType
import java.net.Inet4Address

/** Facts about this phone for the core and the screens. */
object DeviceInfo {
    /**
     * The name others see until the user picks one: the phone's own name
     * from its settings ("Erik's Pixel"), or its model.
     */
    fun defaultName(context: Context): String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: Build.MODEL

    /** A tablet by Android's own measure: at least 600 dp on its shortest side. */
    fun type(context: Context): DeviceType =
        if (context.resources.configuration.smallestScreenWidthDp >= 600) DeviceType.TABLET else DeviceType.PHONE

    /**
     * This phone's IPv4 address on its current network, for "This phone's
     * address" on the address screen, or null when it has none.
     */
    fun address(context: Context): String? {
        val connectivity = context.getSystemService(ConnectivityManager::class.java) ?: return null
        val network = connectivity.activeNetwork ?: return null
        val link: LinkProperties = connectivity.getLinkProperties(network) ?: return null
        return link.linkAddresses
            .map { it.address }
            .firstOrNull { it is Inet4Address && !it.isLoopbackAddress }
            ?.hostAddress
    }
}
