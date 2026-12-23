// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The secrets of the core library, such as the key of the archive, each in a
 * file that only this phone can decrypt. The key of the files is made by the
 * phone's secure hardware and never leaves it.
 *
 * Rust calls this through JNI and finds it by name
 * (`core/usir-platform/src/android/secrets.rs`), and R8 has to keep it
 * (`consumer-rules.pro`). Whatever goes wrong is an exception: the core
 * library must not take a secret that it cannot read for one that is not
 * there, and make a new one.
 *
 * After a restart the files can be read once the user has unlocked the phone
 * for the first time; the key asks for nothing more, because notifications
 * also need it while the phone is locked.
 */
@Suppress("unused") // Only Rust calls it.
internal object SecretFiles {
    private const val KEYSTORE = "AndroidKeyStore"
    private const val KEY = "org.usir.core.secrets"
    private const val CIPHER = "AES/GCM/NoPadding"

    // A file: this byte, the nonce, then the secret and its tag.
    private const val VERSION: Byte = 1
    private const val NONCE_BYTES = 12
    private const val TAG_BITS = 128

    @JvmStatic
    @Synchronized
    fun get(
        context: Context,
        name: String,
    ): ByteArray? {
        val file = file(context, name)
        val contents = ifThere { read(file) } ?: return null
        if (contents.size <= 1 + NONCE_BYTES || contents[0] != VERSION) throw GeneralSecurityException("not a secret of this version")
        val key = key() ?: throw GeneralSecurityException("the key of the secrets is gone")
        return Cipher.getInstance(CIPHER).run {
            init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, contents, 1, NONCE_BYTES))
            updateAAD(name.toByteArray())
            doFinal(contents, 1 + NONCE_BYTES, contents.size - 1 - NONCE_BYTES)
        }
    }

    @JvmStatic
    @Synchronized
    fun put(
        context: Context,
        name: String,
        secret: ByteArray,
    ) {
        val cipher = Cipher.getInstance(CIPHER)
        // The hardware chooses the nonce.
        cipher.init(Cipher.ENCRYPT_MODE, key() ?: newKey())
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.doFinal(secret)
        check(cipher.iv.size == NONCE_BYTES)
        replace(file(context, name), byteArrayOf(VERSION) + cipher.iv + sealed)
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

    private fun key(): SecretKey? {
        val keys = KeyStore.getInstance(KEYSTORE)
        keys.load(null)
        return keys.getKey(KEY, null) as SecretKey?
    }

    private fun newKey(): SecretKey {
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec
                .Builder(KEY, purposes)
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build(),
        )
        return generator.generateKey()
    }
}
