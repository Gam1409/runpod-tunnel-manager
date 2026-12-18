package io.runpod.remote

import org.json.JSONObject
import java.net.Inet4Address
import java.net.InetAddress
import java.security.MessageDigest
import java.util.Base64

fun privateAddress(ip: String): Inet4Address {
    require(ip.matches(Regex("""\d{1,3}(\.\d{1,3}){3}""")))
    val address = InetAddress.getByName(ip)
    require(address is Inet4Address && address.isSiteLocalAddress && address.hostAddress == ip)
    return address
}

fun matchesPin(key: ByteArray, pin: String): Boolean {
    val digest = MessageDigest.getInstance("SHA-256").digest(key)
    return Base64.getUrlEncoder().withoutPadding().encodeToString(digest) == pin
}

data class Peer(val id: String, val ip: String, val pin: String, val token: String) {
    val host get() = "rtm-$id.local"
    fun encode(): String = JSONObject().put("id", id).put("ip", ip)
        .put("pin", pin).put("token", token).toString()

    companion object {
        fun parse(text: String, qr: Boolean): Peer {
            require(text.length <= 2048)
            val obj = JSONObject(text)
            if (qr) require(obj.getInt("v") == 1)
            val peer = Peer(obj.getString("id"), obj.getString("ip"), obj.getString("pin"),
                obj.getString(if (qr) "code" else "token"))
            privateAddress(peer.ip)
            require(peer.id.matches(Regex("[a-z0-9-]{12}")))
            val secret = Regex("[a-zA-Z0-9_-]{43}")
            require(peer.pin.matches(secret) && peer.token.matches(secret))
            return peer
        }
    }
}

data class Pod(val id: String, val name: String, val status: String, val cost: Double, val canStart: Boolean,
               val directPort: Boolean, val hasGateway: Boolean)
data class Tunnel(val name: String, val local: Int, val remote: Int)
data class Profile(val name: String, val valid: Boolean, val tunnels: List<Tunnel>, val hasSavedKey: Boolean)
data class SshSetup(val pod: String, val profile: Int, val status: String)
data class Approval(val pod: String, val endpoint: String, val fingerprint: String, val previous: String?)
private fun JSONObject.optional(key: String) = if (isNull(key)) null else getString(key)
private fun <T> JSONObject.list(key: String, parse: (JSONObject) -> T): List<T> {
    val items = getJSONArray(key)
    return List(items.length()) { parse(items.getJSONObject(it)) }
}

class Dashboard(data: JSONObject) {
    val revision = data.getString("revision")
    val pc = data.getString("pc")
    val selected = data.getString("selected")
    val profile = data.getInt("profile")
    val connected = data.getBoolean("connected")
    val connecting = data.getBoolean("connecting")
    val busy = data.getBoolean("busy")
    val hasKey = data.getBoolean("hasKey")
    val loaded = data.getBoolean("loaded")
    val balance = if (data.isNull("balance")) null else data.getDouble("balance")
    val issue = data.optional("issue")
    val supportsSshSetup = data.optBoolean("supportsSshSetup")
    val sshSetup = data.optJSONObject("sshSetup")?.let {
        SshSetup(it.getString("pod"), it.getInt("profile"), it.getString("status"))
    }
    val pods = data.list("pods") {
        Pod(it.getString("id"), it.getString("name"), it.getString("status"),
            it.getDouble("cost"), it.getBoolean("canStart"),
            it.optBoolean("directPort"), it.optBoolean("hasGateway"))
    }
    val hourly = pods.filter { it.status == "RUNNING" }.sumOf { it.cost }
    val profiles = data.list("profiles") { p ->
        Profile(p.getString("name"), p.getBoolean("valid"), p.list("tunnels") {
            Tunnel(it.getString("name"), it.getInt("local"), it.getInt("remote"))
        }, p.optBoolean("hasSavedKey"))
    }
    val health = data.getJSONArray("health").let { checks -> List(checks.length()) { checks.getBoolean(it) } }
    val approval = data.optJSONObject("trust")?.let {
        Approval(it.getString("pod"), "[${it.getString("ip")}]:${it.getInt("port")}",
            it.getString("fingerprint"), it.optional("previous"))
    }
    val locked = connected || connecting || approval != null
}

data class Command(val action: String, val revision: String, val pod: String = "",
                   val profile: Int? = null, val rate: Double? = null, val fingerprint: String? = null,
                   val method: String? = null) {
    fun json() = JSONObject().put("revision", revision).put("pod", pod)
        .put("profile", profile).put("rate", rate).put("fingerprint", fingerprint).put("method", method)
}
