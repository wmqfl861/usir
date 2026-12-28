// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.app.KeyguardManager
import android.content.Context
import android.os.Build
import android.security.KeyStoreException
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.UserNotAuthenticatedException
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

/**
 * The secrets of the core library, such as the key of the archive, each in a
 * file that only this phone can decrypt. The keys of the files are made by the
 * phone's secure hardware and never leave it.
 *
 * Rust calls this through JNI and finds it by name
 * (`core/usir-platform/src/android/secrets.rs`), and R8 has to keep it
 * (`consumer-rules.pro`). Whatever goes wrong is an exception: the core
 * library must not take a secret that it cannot read for one that is not
 * there, and make a new one. Where the app can do something about it, the
 * message begins with a code of `usir_types::secret_store::codes`.
 *
 * After a restart no file can be read before the user has unlocked the phone
 * for the first time.
 */
@Suppress("unused") // Rust calls it.
internal object SecretFiles {
    private const val LOCKED = "USIR_SECRET_STORE_LOCKED"
    private const val LOST = "USIR_SECRET_STORE_LOST"

    private const val KEYSTORE = "AndroidKeyStore"
    private const val CIPHER = "AES/GCM/NoPadding"

    // A file: the mark of its key, the nonce, then the secret and its tag.
    private const val NONCE_BYTES = 12
    private const val TAG_BITS = 128

    /** How long [keyWork] waits before it tries again. */
    private val PAUSES_MS = longArrayOf(30, 100, 300)

    /** When a secret can be read: each has a key of its own. */
    private enum class Access(
        val mark: Byte,
        val key: String,
    ) {
        /** Notifications also need these while the phone is locked again. */
        AFTER_FIRST_UNLOCK(1, "org.usir.core.secrets"),

        /**
         * From Android 15 on the phone refuses to use this key while it is locked. Before that such keys
         * were lost when the user took off the screen lock; there only [isLocked] stands in the way.
         */
        WHILE_UNLOCKED(2, "org.usir.core.secrets.while_unlocked"),
        ;

        fun isLocked(context: Context) =
            this == WHILE_UNLOCKED && context.getSystemService(KeyguardManager::class.java)!!.isDeviceLocked
    }

    @JvmStatic
    @Synchronized
    fun get(
        context: Context,
        name: String,
    ): ByteArray? {
        val contents = ifThere { read(file(context, name)) } ?: return null
        val mark = contents.firstOrNull() ?: throw failure(LOST, "the file is empty")
        val access =
            Access.entries.find { it.mark == mark } ?: throw GeneralSecurityException("not a secret of this version")
        return keyWork(context, access) {
            if (contents.size < 1 + NONCE_BYTES + TAG_BITS / 8) throw failure(LOST, "the file is too short")
            val key = key(access) ?: throw failure(LOST, "the key is gone")
            Cipher.getInstance(CIPHER).run {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, contents, 1, NONCE_BYTES))
                updateAAD(name.toByteArray())
                doFinal(contents, 1 + NONCE_BYTES, contents.size - 1 - NONCE_BYTES)
            }
        }
    }

    @JvmStatic
    @Synchronized
    fun put(
        context: Context,
        name: String,
        secret: ByteArray,
        whileUnlocked: Boolean,
    ) {
        val access = if (whileUnlocked) Access.WHILE_UNLOCKED else Access.AFTER_FIRST_UNLOCK
        val contents =
            keyWork(context, access) {
                val cipher = encrypting(access)
                cipher.updateAAD(name.toByteArray())
                val sealed = cipher.doFinal(secret)
                // The hardware chooses the nonce.
                check(cipher.iv.size == NONCE_BYTES)
                byteArrayOf(access.mark) + cipher.iv + sealed
            }
        replace(file(context, name), contents)
    }

    @JvmStatic
    @Synchronized
    fun delete(
        context: Context,
        name: String,
    ) {
        val file = file(context, name)
        ifThere { Os.remove(file.path) } ?: return
        sync(file.parentFile!!)
    }

    /**
     * Whether the secure hardware keeps the key of the files, as the system says. A phone without
     * such hardware keeps it in software. Makes the key if there is none yet.
     */
    @Synchronized
    fun isKeyInHardware(context: Context): Boolean {
        val access = Access.AFTER_FIRST_UNLOCK
        return keyWork(context, access) {
            val key = key(access) ?: newKey(access.key, isStrict = false)
            val about = SecretKeyFactory.getInstance(key.algorithm, KEYSTORE).getKeySpec(key, KeyInfo::class.java)
            // What takes its place is only there from Android 12 on.
            @Suppress("DEPRECATION")
            (about as KeyInfo).isInsideSecureHardware
        }
    }

    /** Names are the core library's and may hold anything, so a file is called by the hash of its name. */
    private fun file(
        context: Context,
        name: String,
    ): File {
        val hash = MessageDigest.getInstance("SHA-256").digest(name.toByteArray())
        val directory = File(context.noBackupFilesDir, "secrets")
        directory.mkdirs()
        return File(directory, hash.joinToString("") { "%02x".format(it) })
    }

    /**
     * Null when the file is not there. Everything else that can go wrong stays
     * an exception, which the functions of java.io do not tell apart.
     */
    private inline fun <T> ifThere(work: () -> T): T? =
        try {
            work()
        } catch (e: ErrnoException) {
            if (e.errno != OsConstants.ENOENT) throw e
            null
        }

    private fun read(file: File): ByteArray {
        val descriptor = Os.open(file.path, OsConstants.O_RDONLY, 0)
        try {
            return FileInputStream(descriptor).readBytes()
        } finally {
            Os.close(descriptor)
        }
    }

    /** The new contents or the old ones, also when the phone loses power, and on disk when this returns. */
    private fun replace(
        file: File,
        contents: ByteArray,
    ) {
        val new = File("${file.path}.new")
        FileOutputStream(new).use {
            it.write(contents)
            it.fd.sync()
        }
        Os.rename(new.path, file.path)
        sync(file.parentFile!!)
    }

    private fun sync(directory: File) {
        val descriptor = Os.open(directory.path, OsConstants.O_RDONLY, 0)
        try {
            Os.fsync(descriptor)
        } finally {
            Os.close(descriptor)
        }
    }

    /**
     * Runs [work] with the key for [access], and tells apart why it fails. The secure hardware can be
     * busy with what other apps want of it, and some phones' fails at times for no reason at all: a
     * moment later it works.
     */
    private inline fun <T> keyWork(
        context: Context,
        access: Access,
        work: () -> T,
    ): T {
        val pauses = PAUSES_MS.iterator()
        while (true) {
            if (access.isLocked(context)) throw failure(LOCKED, "it was before")
            try {
                return work()
            } catch (e: Exception) {
                when {
                    access.isLocked(context) || needsUser(e) -> throw failure(LOCKED, e)
                    isForGood(e) -> throw failure(LOST, e)
                    !pauses.hasNext() -> throw e
                }
            }
            Thread.sleep(pauses.nextLong())
        }
    }

    private fun failure(
        code: String,
        why: Any,
    ) = GeneralSecurityException("$code: $why", why as? Exception)

    /** For its secure hardware the phone can count as locked a moment longer than for the user. */
    private fun needsUser(e: Exception) =
        e.causes().any {
            it is UserNotAuthenticatedException ||
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && it is KeyStoreException &&
                it.requiresUserAuthentication()
        }

    /**
     * Whether nobody will read again what the key has encrypted, or not this file. Everything else
     * that goes wrong in the secure hardware may pass.
     */
    private fun isForGood(e: Exception) =
        e.causes().any {
            it is AEADBadTagException || it is KeyPermanentlyInvalidatedException ||
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && it is KeyStoreException &&
                it.numericErrorCode == KeyStoreException.ERROR_KEY_CORRUPTED
        }

    private fun Exception.causes() = generateSequence<Throwable>(this) { it.cause }

    /** Whatever a key that is gone has encrypted is lost anyway: a new one takes its place. */
    private fun encrypting(access: Access): Cipher {
        val cipher = Cipher.getInstance(CIPHER)
        try {
            key(access)?.let {
                cipher.init(Cipher.ENCRYPT_MODE, it)
                return cipher
            }
        } catch (e: Exception) {
            if (!isForGood(e)) throw e
        }
        cipher.init(Cipher.ENCRYPT_MODE, newKey(access.key, isStrict = access == Access.WHILE_UNLOCKED))
        return cipher
    }

    /**
     * Null when the phone does not have it. Before Android 12 the system says the same when it could
     * not ask the secure hardware, so there it has to find another key first.
     */
    private fun key(access: Access): SecretKey? {
        keys().getKey(access.key, null)?.let { return it as SecretKey }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return null
        val trial = "org.usir.core.trial"
        newKey(trial, isStrict = false)
        keys().getKey(trial, null) ?: throw GeneralSecurityException("the Keystore does not answer")
        keys().deleteEntry(trial)
        return keys().getKey(access.key, null) as SecretKey?
    }

    private fun keys() = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun newKey(
        name: String,
        isStrict: Boolean,
    ): SecretKey {
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val about =
            KeyGenParameterSpec
                .Builder(name, purposes)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        if (isStrict && Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            about.setUnlockedDeviceRequired(true)
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(about.build())
        return generator.generateKey()
    }
}
