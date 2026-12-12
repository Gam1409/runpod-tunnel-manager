package io.runpod.remote

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.MediaType.Companion.toMediaType
import org.json.JSONObject
import java.io.IOException
import java.net.Proxy
import java.security.KeyStore
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Base64
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

class PeerStore(context: Context) {
    private val prefs = context.getSharedPreferences("mobile", Context.MODE_PRIVATE)
    private val alias = "rtm-peer-v1"
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return store.getKey(alias, null) as? SecretKey ?: KeyGenerator
            .getInstance("AES", "AndroidKeyStore").apply {
                init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            }.generateKey()
    }

    fun save(peer: Peer?) {
        if (peer == null) {
            check(prefs.edit().remove("peer").commit())
            return
        }
        val aes = Cipher.getInstance("AES/GCM/NoPadding")
        aes.init(Cipher.ENCRYPT_MODE, key())
        val bytes = aes.iv + aes.doFinal(peer.encode().toByteArray())
        check(prefs.edit().putString("peer", Base64.getEncoder().encodeToString(bytes)).commit())
    }

    fun load(): Peer? {
        val encoded = prefs.getString("peer", null) ?: return null
        val bytes = Base64.getDecoder().decode(encoded)
        val aes = Cipher.getInstance("AES/GCM/NoPadding")
        aes.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
        return Peer.parse(String(aes.doFinal(bytes, 12, bytes.size - 12)), false)
    }
}

// The QR's SPKI digest is the sole trust anchor for this self-signed LAN server.
// OkHttp also checks the DNS SAN against the installation-specific .local hostname.
internal class PinnedTrust(private val pin: String) : X509TrustManager {
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String): Unit =
        throw CertificateException()
    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        val cert = chain.singleOrNull() ?: throw CertificateException()
        if (!matchesPin(cert.publicKey.encoded, pin)) throw CertificateException()
        cert.checkValidity()
        cert.verify(cert.publicKey)
    }
}

class HttpError(val code: Int) : IOException()

class Connection(context: Context, private val peer: Peer) {
    private val client: OkHttpClient
    init {
        val cm = context.getSystemService(ConnectivityManager::class.java)
        val wifi = cm.activeNetwork?.takeIf {
            cm.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
        } ?: throw IOException("Wi-Fi")
        val trust = PinnedTrust(peer.pin)
        val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
        client = OkHttpClient.Builder()
            .socketFactory(wifi.socketFactory)
            .proxy(Proxy.NO_PROXY)
            .dns(object : Dns {
                override fun lookup(hostname: String) = listOf(privateAddress(peer.ip))
            })
            .sslSocketFactory(tls.socketFactory, trust)
            .retryOnConnectionFailure(false).followRedirects(false).followSslRedirects(false)
            .connectTimeout(2, TimeUnit.SECONDS).callTimeout(6, TimeUnit.SECONDS).build()
    }

    fun request(action: String, payload: JSONObject? = null): JSONObject {
        val request = Request.Builder().url("https://${peer.host}:18443/api/v1/$action")
        if (action != "pair") request.header("Authorization", "Bearer ${peer.token}")
        if (payload != null) request.post(payload.toString().toRequestBody("application/json".toMediaType()))
        client.newCall(request.build()).execute().use {
            if (!it.isSuccessful) throw HttpError(it.code)
            return JSONObject(it.body!!.string())
        }
    }
}

// Discovery provides an address hint only. The original pin remains mandatory.
@Suppress("DEPRECATION")
class Discovery(context: Context, private val peer: Peer, private val found: (String) -> Unit) :
    NsdManager.DiscoveryListener, NsdManager.ResolveListener {
    private val nsd = context.getSystemService(NsdManager::class.java)
    fun start() = nsd.discoverServices("_rtm._tcp.", NsdManager.PROTOCOL_DNS_SD, this)
    fun stop() { runCatching { nsd.stopServiceDiscovery(this) } }
    override fun onServiceFound(info: NsdServiceInfo) {
        if (info.serviceName == "rtm-${peer.id}") runCatching { nsd.resolveService(info, this) }
    }
    override fun onServiceResolved(info: NsdServiceInfo) {
        val ip = info.host?.hostAddress ?: return
        if (info.port == 18443 && runCatching { privateAddress(ip) }.isSuccess) found(ip)
    }
    override fun onDiscoveryStarted(type: String) {}
    override fun onDiscoveryStopped(type: String) {}
    override fun onStartDiscoveryFailed(type: String, error: Int) { stop() }
    override fun onStopDiscoveryFailed(type: String, error: Int) {}
    override fun onServiceLost(info: NsdServiceInfo) {}
    override fun onResolveFailed(info: NsdServiceInfo, error: Int) {}
}
