package io.runpod.remote

import android.app.Application
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject

enum class Problem { STORAGE, PAIR, OFFLINE, REVOKED, CONFLICT, UNKNOWN }
data class UiState(val paired: Boolean = false, val dashboard: Dashboard? = null,
                   val working: Boolean = false, val problem: Problem? = null)

class RemoteModel(private val app: Application) : AndroidViewModel(app) {
    private val store = PeerStore(app)
    private var peer = runCatching { store.load() }
    private val mutable = MutableStateFlow(UiState(peer.getOrNull() != null,
        problem = if (peer.isFailure) Problem.STORAGE else null))
    val state = mutable.asStateFlow()
    private var connection: Connection? = null
    private var discovery: Discovery? = null
    private var hint: String? = null
    private val lock = Mutex()

    suspend fun poll() {
        try {
            while (currentCoroutineContext().isActive) {
                lock.withLock { peer.getOrNull()?.let { request(it, null) } }
                delay(3000)
            }
        } finally {
            discovery?.stop()
            discovery = null
        }
    }

    private suspend fun request(saved: Peer, command: Command?) {
        val target = if (command == null && hint != null) saved.copy(ip = hint!!) else saved
        hint = null
        try {
            val (client, board) = withContext(Dispatchers.IO) {
                val client = connection ?: Connection(app, target)
                client to Dashboard(client.request(command?.action ?: "state", command?.json()))
            }
            if (saved != target) {
                peer = Result.success(target)
                withContext(Dispatchers.IO) { store.save(target) }
            }
            discovery?.stop()
            discovery = null
            connection = client
            val previous = mutable.value.problem
            val retained = previous?.takeIf { command == null && it in listOf(Problem.CONFLICT, Problem.UNKNOWN) }
            mutable.value = UiState(true, board, problem = retained)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            connection = null
            val problem = when {
                e is HttpError && e.code == 401 -> Problem.REVOKED
                e is HttpError && e.code == 409 -> Problem.CONFLICT
                command != null || mutable.value.problem == Problem.UNKNOWN -> Problem.UNKNOWN
                else -> Problem.OFFLINE
            }
            mutable.value = UiState(true, problem = problem)
            if (discovery == null && e !is HttpError) {
                discovery = Discovery(app, saved) { ip ->
                    viewModelScope.launch { if (peer.getOrNull() == saved && connection == null) hint = ip }
                }.also { runCatching { it.start() } }
            }
        }
    }

    fun execute(command: Command) {
        if (mutable.value.working) return
        viewModelScope.launch {
            lock.withLock {
                val saved = peer.getOrNull() ?: return@withLock
                if (mutable.value.dashboard?.revision != command.revision) {
                    mutable.value = mutable.value.copy(problem = Problem.CONFLICT)
                    return@withLock
                }
                mutable.value = mutable.value.copy(working = true)
                request(saved, command)
            }
        }
    }

    fun pair(raw: String) {
        if (mutable.value.working || mutable.value.paired) return
        viewModelScope.launch {
            lock.withLock {
                if (mutable.value.paired) return@withLock
                mutable.value = UiState(working = true)
                try {
                    val saved = withContext(Dispatchers.IO) {
                        val code = Peer.parse(raw, true)
                        val response = Connection(app, code).request("pair",
                            JSONObject().put("code", code.token).put("name", Build.MODEL))
                        val paired = code.copy(token = response.getString("token"))
                        store.save(paired)
                        paired
                    }
                    peer = Result.success(saved)
                    mutable.value = UiState(true)
                    request(saved, null)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    mutable.value = UiState(problem = Problem.PAIR)
                }
            }
        }
    }

    fun dismiss() { mutable.value = mutable.value.copy(problem = null) }

    fun forget() {
        viewModelScope.launch {
            lock.withLock {
                if (runCatching { store.save(null) }.isFailure) {
                    mutable.value = mutable.value.copy(problem = Problem.STORAGE)
                    return@withLock
                }
                discovery?.stop()
                discovery = null
                connection = null
                hint = null
                peer = Result.success(null)
                mutable.value = UiState()
            }
        }
    }
}
