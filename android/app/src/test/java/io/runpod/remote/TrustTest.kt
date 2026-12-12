package io.runpod.remote

import okhttp3.tls.HeldCertificate
import org.junit.Assert.assertThrows
import org.junit.Test
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.util.Base64

class TrustTest {
    @Test fun onlyScannedServerKeyIsTrusted() {
        val pc = HeldCertificate.Builder().commonName("rtm-test.local").build()
        val impostor = HeldCertificate.Builder().commonName("rtm-test.local").build()
        val pin = Base64.getUrlEncoder().withoutPadding().encodeToString(
            MessageDigest.getInstance("SHA-256").digest(pc.certificate.publicKey.encoded))
        val trust = PinnedTrust(pin)
        trust.checkServerTrusted(arrayOf(pc.certificate), "EC")
        assertThrows(CertificateException::class.java) {
            trust.checkServerTrusted(arrayOf(impostor.certificate), "EC")
        }
        assertThrows(CertificateException::class.java) {
            trust.checkServerTrusted(emptyArray(), "EC")
        }
    }
}
