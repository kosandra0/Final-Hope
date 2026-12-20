package app.finalhope.messenger

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Seals the identity key with an AES key that never leaves Android Keystore.
 * Called from Rust (protector_android.rs); returns null when Keystore fails.
 * Output: 12-byte nonce, then AES-256-GCM ciphertext with its tag.
 */
object KeyVault {
  private const val STORE = "AndroidKeyStore"
  private const val ALIAS = "finalhope.identity.v1"
  private const val TRANSFORMATION = "AES/GCM/NoPadding"
  private const val NONCE_BYTES = 12
  private const val TAG_BITS = 128

  /** Ties sealed data to this purpose. It is not a secret. */
  private val PURPOSE = "FINAL-HOPE identity key v1".toByteArray()

  @JvmStatic
  fun protect(secret: ByteArray): ByteArray? = attempt {
    val cipher = Cipher.getInstance(TRANSFORMATION)
    cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: createKey())
    check(cipher.iv.size == NONCE_BYTES)
    cipher.updateAAD(PURPOSE)
    cipher.iv + cipher.doFinal(secret)
  }

  /** Never creates a key: without the original one the data cannot be opened. */
  @JvmStatic
  fun unprotect(sealed: ByteArray): ByteArray? = attempt {
    val key = checkNotNull(existingKey())
    val cipher = Cipher.getInstance(TRANSFORMATION)
    cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, sealed, 0, NONCE_BYTES))
    cipher.updateAAD(PURPOSE)
    cipher.doFinal(sealed, NONCE_BYTES, sealed.size - NONCE_BYTES)
  }

  private fun existingKey(): SecretKey? =
    KeyStore.getInstance(STORE).apply { load(null) }.getKey(ALIAS, null) as SecretKey?

  private fun createKey(): SecretKey {
    val spec =
      KeyGenParameterSpec.Builder(
          ALIAS,
          KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE)
      .apply { init(spec) }
      .generateKey()
  }

  private inline fun attempt(work: () -> ByteArray): ByteArray? =
    try {
      work()
    } catch (_: Exception) {
      null
    }
}
