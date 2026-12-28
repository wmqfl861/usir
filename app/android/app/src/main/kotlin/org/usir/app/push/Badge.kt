// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.content.Context
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.RemoteException
import android.util.Log
import java.util.concurrent.Executors

/**
 * The number on the app's icon, for the home screens that want to be told. The others make it out
 * of the notifications that are there, of which each says for how many messages it is
 * ([MessageNotice]), or show a dot only.
 *
 * Huawei says how to do it (https://dev.to/hmscore/how-to-implement-app-icon-badges-4c0d). That
 * phones of Honor and vivo take the same is what people have found. Where it does not work, or the
 * user wants no number, there is none.
 */
internal object Badge {
    /** What takes the number on phones of Huawei, Honor and vivo; the manifest names them, too. */
    private val homes =
        listOf(
            "com.huawei.android.launcher.settings",
            "com.hihonor.android.launcher.settings",
            "com.vivo.abe.provider.launcher.notification.num",
        )

    /** One after the other, so that the last number stays. */
    private val queue = Executors.newSingleThreadExecutor()

    fun set(
        context: Context,
        number: Int,
    ) = queue.execute {
        val packages = context.packageManager
        val entry = packages.getLaunchIntentForPackage(context.packageName)?.component
        for (home in homes) {
            // Only what came with the phone, not an app that calls itself so.
            val isHere = packages.resolveContentProvider(home, PackageManager.MATCH_SYSTEM_ONLY) != null
            if (isHere && entry != null) tell(context, home, entry.className, number)
        }
    }

    private fun tell(
        context: Context,
        home: String,
        entry: String,
        number: Int,
    ) {
        val badge = Bundle()
        badge.putString("package", context.packageName)
        badge.putString("class", entry)
        badge.putInt("badgenumber", number)
        try {
            // When the home screen crashes meanwhile, this app does not end with it.
            context.contentResolver.acquireUnstableContentProviderClient(home)?.use {
                it.call("change_badge", null, badge)
            }
        } catch (e: RemoteException) {
            Log.i(TAG, "no number on the icon: the home screen has ended")
        } catch (e: RuntimeException) {
            // Whatever the other side throws, such as for a permission.
            Log.i(TAG, "no number on the icon: ${e.javaClass.simpleName}")
        }
    }
}
