package app.pim.mobile

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Fingerprint unlock. The vault password is encrypted with an AES key that
 * lives in the Android Keystore (secure hardware) and can only be used right
 * after a strong biometric check. Enrolling a new fingerprint, or removing
 * them all, destroys the key: then the password is needed once again.
 * Only this phone's unlock changes; the vault and sync are untouched.
 */
object Biometric {
    private const val KEY = "pim-biometric-unlock"
    private const val PREFS = "biometric"
    private const val IV = "iv"
    private const val CT = "ct"

    enum class State { Ready, NoneEnrolled, Unavailable }

    fun state(ctx: Context): State = when (BiometricManager.from(ctx).canAuthenticate(BIOMETRIC_STRONG)) {
        BiometricManager.BIOMETRIC_SUCCESS -> State.Ready
        BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED -> State.NoneEnrolled
        else -> State.Unavailable
    }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun enabled(ctx: Context): Boolean = prefs(ctx).contains(CT) && keyStore().containsAlias(KEY)

    fun disable(ctx: Context) {
        prefs(ctx).edit().clear().commit()
        runCatching { keyStore().deleteEntry(KEY) }
    }

    /** Asks for a fingerprint, then saves [password] for later unlocks. */
    fun enable(activity: FragmentActivity, password: String, done: (error: String?) -> Unit) {
        disable(activity)
        val cipher = try {
            Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, newKey()) }
        } catch (e: Exception) {
            disable(activity)
            return done("Couldn't set up fingerprint unlock: ${e.message}")
        }
        prompt(activity, cipher, "Turn on fingerprint unlock", { c ->
            val ct = c.doFinal(password.toByteArray(Charsets.UTF_8))
            prefs(activity).edit()
                .putString(IV, Base64.encodeToString(c.iv, Base64.NO_WRAP))
                .putString(CT, Base64.encodeToString(ct, Base64.NO_WRAP))
                .commit()
            done(null)
        }, { err ->
            disable(activity)
            done(err ?: "Cancelled: fingerprint unlock is still off.")
        })
    }

    /**
     * Asks for a fingerprint and hands back the saved password.
     * [failed] gets null when the person just cancelled.
     */
    fun unlock(activity: FragmentActivity, got: (password: String) -> Unit, failed: (error: String?) -> Unit) {
        val p = prefs(activity)
        val cipher = try {
            val key = keyStore().getKey(KEY, null) as SecretKey
            val iv = Base64.decode(p.getString(IV, null), Base64.NO_WRAP)
            Cipher.getInstance(TRANSFORM).apply { init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv)) }
        } catch (_: KeyPermanentlyInvalidatedException) {
            disable(activity)
            return failed("The fingerprints on this phone changed. Unlock with your password, then turn fingerprint unlock on again in Settings.")
        } catch (e: Exception) {
            disable(activity)
            return failed("Fingerprint unlock stopped working (${e.message}). Use your password.")
        }
        prompt(activity, cipher, "Unlock Tenebrary", { c ->
            val pw = c.doFinal(Base64.decode(p.getString(CT, null), Base64.NO_WRAP))
            got(String(pw, Charsets.UTF_8))
            pw.fill(0)
        }, failed)
    }

    private fun prompt(
        activity: FragmentActivity,
        cipher: Cipher,
        title: String,
        ok: (Cipher) -> Unit,
        failed: (String?) -> Unit,
    ) {
        val callback = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                val c = result.cryptoObject?.cipher ?: return failed("The fingerprint check returned no key.")
                try {
                    ok(c)
                } catch (e: Exception) {
                    failed("Fingerprint unlock failed: ${e.message}")
                }
            }

            override fun onAuthenticationError(code: Int, msg: CharSequence) {
                val cancelled = code == BiometricPrompt.ERROR_USER_CANCELED ||
                    code == BiometricPrompt.ERROR_NEGATIVE_BUTTON ||
                    code == BiometricPrompt.ERROR_CANCELED
                failed(if (cancelled) null else msg.toString())
            }
            // onAuthenticationFailed (a finger that didn't match): the prompt says so and keeps waiting.
        }
        val info = BiometricPrompt.PromptInfo.Builder()
            .setTitle(title)
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .setNegativeButtonText("Use password")
            .setConfirmationRequired(false)
            .build()
        BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            .authenticate(info, BiometricPrompt.CryptoObject(cipher))
    }

    private const val TRANSFORM = "AES/GCM/NoPadding"

    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun newKey(): SecretKey {
        val spec = KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
            .apply {
                // Every use needs a fresh strong-biometric check (no device-PIN fallback).
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                }
            }
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply { init(spec) }
            .generateKey()
    }
}
