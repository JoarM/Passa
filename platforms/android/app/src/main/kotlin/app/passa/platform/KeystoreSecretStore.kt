package app.passa.platform

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import app.passa.core.SecretStore
import app.passa.core.StorageException
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the device's private key encrypted with an AES key held in the
 * Android Keystore (architecture.md §6). Each value is a file in [folder]:
 * the 12-byte GCM nonce, then the ciphertext and tag.
 *
 * The Keystore key never leaves this phone, and the app's data isn't backed
 * up (the manifest turns backup off): a restored copy of the key on another
 * phone would make it the same device to everyone else.
 */
class KeystoreSecretStore(
    private val folder: File,
    /** Tests use their own, so they don't touch the app's key. */
    private val alias: String = "app.passa.secrets",
) : SecretStore {
    private val lock = Any()

    override fun get(key: String): ByteArray? = synchronized(lock) {
        val file = file(key)
        if (!file.exists()) {
            return null
        }
        val wrapping = existingKey()
        if (wrapping == null) {
            // The Keystore key is gone (e.g. the app's data was restored
            // without it), so the value can't be read again: start over
            // with a new identity rather than failing at every launch.
            file.delete()
            return null
        }
        try {
            val blob = AtomicFile(file).readFully()
            if (blob.size <= NONCE_BYTES) {
                throw StorageException.Io("the saved key is damaged")
            }
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, wrapping, GCMParameterSpec(TAG_BITS, blob, 0, NONCE_BYTES))
            cipher.doFinal(blob, NONCE_BYTES, blob.size - NONCE_BYTES)
        } catch (e: StorageException) {
            throw e
        } catch (e: Exception) {
            throw StorageException.Io("couldn't read the key from the Android Keystore: $e")
        }
    }

    override fun set(key: String, value: ByteArray) = synchronized(lock) {
        val file = AtomicFile(file(key))
        try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            // The Keystore picks a random nonce for every encryption.
            cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: newKey())
            val sealed = cipher.iv + cipher.doFinal(value)
            folder.mkdirs()
            val out = file.startWrite()
            try {
                out.write(sealed)
                file.finishWrite(out)
            } catch (e: Exception) {
                file.failWrite(out)
                throw e
            }
        } catch (e: Exception) {
            throw StorageException.Io("couldn't save the key with the Android Keystore: $e")
        }
    }

    override fun delete(key: String) = synchronized(lock) {
        AtomicFile(file(key)).delete()
    }

    private fun file(key: String): File {
        if (!KEY_NAME.matches(key)) {
            throw StorageException.InvalidPath("not a key name: $key")
        }
        return File(folder, "$key.sealed")
    }

    private fun existingKey(): SecretKey? {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        return store.getKey(alias, null) as? SecretKey
    }

    private fun newKey(): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    /** For tests: removes the Keystore key too. */
    internal fun deleteKeystoreKey() {
        KeyStore.getInstance(KEYSTORE).apply { load(null) }.deleteEntry(alias)
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val NONCE_BYTES = 12
        const val TAG_BITS = 128
        val KEY_NAME = Regex("[A-Za-z0-9._-]{1,64}")
    }
}
