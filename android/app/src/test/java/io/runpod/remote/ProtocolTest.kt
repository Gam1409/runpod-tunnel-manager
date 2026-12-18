package io.runpod.remote

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProtocolTest {
    private val secret = "a".repeat(43)
    private fun qr() = JSONObject().put("v", 1).put("ip", "192.168.10.2")
        .put("id", "sample123456").put("pin", secret).put("code", secret)

    @Test fun onlyPrivateNumericWifiAddresses() {
        for (ip in listOf("127.0.0.1", "localhost", "172.32.0.1", "192.168.1.1:99", "169.254.1.4", "8.8.8.8")) {
            assertThrows(IllegalArgumentException::class.java) { privateAddress(ip) }
        }
        assertTrue(privateAddress("172.31.0.1").isSiteLocalAddress)
    }

    @Test fun qrAndEncryptedPayloadHaveSeparateFormats() {
        val peer = Peer.parse(qr().toString(), true)
        assertEquals("rtm-sample123456.local", peer.host)
        assertEquals(peer, Peer.parse(peer.encode(), false))
        assertThrows(IllegalArgumentException::class.java) { Peer.parse(qr().put("v", 2).toString(), true) }
        assertThrows(IllegalArgumentException::class.java) { Peer.parse(qr().put("code", "x").toString(), true) }
    }

    @Test fun wrongKeyDoesNotMatch() {
        val pin = "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
        assertTrue(matchesPin("abc".toByteArray(), pin))
        assertFalse(matchesPin("abcd".toByteArray(), pin))
    }

    @Test fun startUsesConfirmedPriceAndRevision() {
        val body = Command("pods/start", "r1", "alpha", rate = 0.125).json()
        assertEquals("r1", body.getString("revision"))
        assertEquals("alpha", body.getString("pod"))
        assertEquals(0.125, body.getDouble("rate"), 0.0)
        assertFalse(body.has("profile"))
    }

    @Test fun setupUsesOnlyTheSavedProfileAndFixedMethod() {
        val cmd = Command("ssh/configure", "r2", "p1", profile = 2, method = "exec")
        val body = cmd.json()
        assertEquals(4, body.length())
        assertEquals("p1", body.getString("pod"))
        assertEquals(2, body.getInt("profile"))
        assertEquals("r2", body.getString("revision"))
        assertEquals("exec", body.getString("method"))
        assertEquals("gateway", cmd.copy(method = "gateway").json().getString("method"))
    }

    @Test fun parseDashboardAndApproval() {
        val s = Dashboard(JSONObject("""{
          "pc":"PC","selected":"a","revision":"rev","profile":0,
          "busy":false,"connected":false,"connecting":false,"loaded":true,
          "hasKey":true,"balance":null,"issue":null,"health":[],
          "pods":[{"id":"a","name":"A","status":"RUNNING","cost":1.25,"canStart":false},
                  {"id":"b","name":"B","status":"EXITED","cost":2.5,"canStart":true}],
          "profiles":[{"name":"LLM","valid":true,"tunnels":[{"name":"Web","local":18000,"remote":8000}]}],
          "trust":{"pod":"a","ip":"10.1.2.3","port":2222,"fingerprint":"new","previous":"old"}
        }"""))
        assertEquals(1.25, s.hourly, 0.0)
        assertNull(s.balance)
        assertTrue(s.locked)
        assertFalse(s.supportsSshSetup)
        assertNull(s.sshSetup)
        assertEquals("old", s.approval?.previous)
        assertEquals(18000, s.profiles.single().tunnels.single().local)
    }
}
