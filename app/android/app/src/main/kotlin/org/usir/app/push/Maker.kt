// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.os.Build
import java.util.Locale

/**
 * A maker whose phones soon end an app that is not on the screen, and keep it from starting by
 * itself, until the user allows that in settings of the maker's own. How they are set no app can
 * ask. [label] is the name that Dart has for it (app/lib/platform/push.dart).
 *
 * Only Samsung documents how to open the page
 * (https://developer.samsung.com/mobile/app-management.html). The others are what people have found
 * on phones: the names change with the versions, and some phones let no app open the page.
 */
internal enum class Maker(
    val label: String,
    private val manufacturers: Set<String>,
    private val pages: List<Intent>,
) {
    /** Honor was a part of it until 2020. */
    HUAWEI(
        "huawei",
        setOf("huawei", "honor"),
        pages(
            "com.huawei.systemmanager/.startupmgr.ui.StartupNormalAppListActivity",
            "com.hihonor.systemmanager/.startupmgr.ui.StartupNormalAppListActivity",
            "com.huawei.systemmanager/.appcontrol.activity.StartupAppControlActivity",
            "com.hihonor.systemmanager/.appcontrol.activity.StartupAppControlActivity",
            "com.huawei.systemmanager/.optimize.process.ProtectActivity",
        ),
    ),
    XIAOMI(
        "xiaomi",
        setOf("xiaomi"),
        pages("com.miui.securitycenter/com.miui.permcenter.autostart.AutoStartManagementActivity"),
    ),

    /** With OnePlus and realme, whose phones have the same settings by now. */
    OPPO(
        "oppo",
        setOf("oppo", "oneplus", "realme"),
        pages(
            "com.coloros.safecenter/.permission.startup.StartupAppListActivity",
            "com.coloros.safecenter/.startupapp.StartupAppListActivity",
            "com.oppo.safe/.permission.startup.StartupAppListActivity",
            "com.oneplus.security/.chainlaunch.view.ChainLaunchAppListActivity",
        ),
    ),
    VIVO(
        "vivo",
        setOf("vivo"),
        pages(
            "com.vivo.permissionmanager/.activity.BgStartUpManagerActivity",
            "com.iqoo.secure/.ui.phoneoptimize.BgStartUpManager",
        ),
    ),

    /** The apps that never sleep. The second is for phones sold in mainland China. */
    SAMSUNG(
        "samsung",
        setOf("samsung"),
        listOf("com.samsung.android.lool", "com.samsung.android.sm_cn").map {
            Intent("com.samsung.android.sm.ACTION_OPEN_CHECKABLE_LISTACTIVITY")
                .setPackage(it)
                .putExtra("activity_type", 2)
        },
    ), ;

    /** Opens its page; false when this phone has none of those above. */
    fun openSettings(activity: Activity): Boolean =
        pages.any {
            try {
                activity.startActivity(it)
                true
            } catch (_: ActivityNotFoundException) {
                false
            } catch (_: SecurityException) {
                false
            }
        }

    companion object {
        /** That of this phone; null when it has no such settings, or nobody has told us. */
        fun ofThisPhone(): Maker? {
            val manufacturer = Build.MANUFACTURER.lowercase(Locale.ROOT)
            return entries.firstOrNull { manufacturer in it.manufacturers }
        }
    }
}

private fun pages(vararg names: String): List<Intent> =
    names.map { Intent().setComponent(ComponentName.unflattenFromString(it)) }
