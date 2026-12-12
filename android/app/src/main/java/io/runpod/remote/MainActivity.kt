package io.runpod.remote

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.*
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.*
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import java.util.Locale

class MainActivity : ComponentActivity() {
    private val model by viewModels<RemoteModel>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        lifecycleScope.launch { repeatOnLifecycle(Lifecycle.State.STARTED) { model.poll() } }
        val prefs = getSharedPreferences("appearance", MODE_PRIVATE)
        setContent {
            var dark by remember { mutableStateOf(prefs.getBoolean("dark", true)) }
            var ru by remember { mutableStateOf(prefs.getBoolean("ru", Locale.getDefault().language == "ru")) }
            var settings by rememberSaveable { mutableStateOf(false) }
            var scanning by remember { mutableStateOf(false) }
            var forget by remember { mutableStateOf(false) }
            val state by model.state.collectAsStateWithLifecycle()
            val board = state.dashboard
            fun t(r: String, e: String) = if (ru) r else e
            BackHandler(settings || scanning) { settings = false; scanning = false }
            RunPodTheme(dark) {
                Surface(color = palette.background, modifier = Modifier.fillMaxSize()) {
                    val scroll = key(settings, scanning, state.paired) { rememberScrollState() }
                    Column(Modifier.safeDrawingPadding().verticalScroll(scroll).padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Image(painterResource(R.drawable.cube), null, Modifier.size(42.dp))
                            Column(Modifier.weight(1f).padding(start = 9.dp)) {
                                Text("RunPod", fontSize = 21.sp, fontWeight = FontWeight.Bold)
                                Text("Tunnel Manager · Remote", fontSize = 12.sp, color = muted)
                            }
                            TextButton(onClick = { settings = !settings; scanning = false }) {
                                Text(if (settings) t("Назад", "Back") else t("Настройки", "Settings"),
                                    fontSize = 13.sp, color = palette.onSurface)
                            }
                        }
                        if (state.paired) {
                            val label = board?.pc ?: t("Нет связи с ПК", "PC offline")
                            Row {
                                Text("●  ", color = if (board == null) Amber else Green)
                                Text(label)
                            }
                        }
                        if (state.working) LinearProgressIndicator(Modifier.fillMaxWidth())
                        state.problem?.let {
                            Panel {
                                Text(when (it) {
                                    Problem.PAIR -> t("Проверьте Wi-Fi и отсканируйте новый код на ПК. Если телефон уже привязан, отзовите доступ на ПК.", "Check Wi-Fi and scan a fresh code. Revoke the old phone on the PC if already paired.")
                                    Problem.OFFLINE -> t("Проверьте Wi-Fi и запустите приложение на ПК. Повторяем подключение…", "Check Wi-Fi and start the desktop app. Reconnecting…")
                                    Problem.REVOKED -> t("Доступ отозван. Забудьте ПК в настройках и выполните сопряжение снова.", "Access revoked. Forget this PC in Settings and pair again.")
                                    Problem.CONFLICT -> t("Состояние изменилось. Проверьте данные и повторите действие.", "State changed. Review before retrying.")
                                    Problem.STORAGE -> t("Ошибка хранилища Android.", "Android storage error.")
                                    Problem.UNKNOWN -> t("Ответ не получен. Проверьте состояние Pod перед повтором.", "No response. Verify Pod status before retrying.")
                                })
                                if (board != null) TextButton(onClick = model::dismiss) { Text("OK", color = palette.onSurface) }
                            }
                        }
                        when {
                            settings -> {
                                Panel {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(t("Тёмная тема", "Dark theme"), Modifier.weight(1f))
                                        Switch(dark, { dark = it; prefs.edit().putBoolean("dark", it).apply() })
                                    }
                                    Picker(t("Язык", "Language"), listOf("Русский", "English"), if (ru) 0 else 1, true) {
                                        ru = it == 0
                                        prefs.edit().putBoolean("ru", ru).apply()
                                    }
                                }
                                if (state.paired) Action(t("Забыть компьютер", "Forget PC"), !state.working, Danger) { forget = true }
                            }
                            !state.paired -> Panel {
                                Text(t("Первое подключение", "First connection"), fontSize = 21.sp)
                                Text(t("Подключите телефон к домашнему Wi-Fi. На ПК откройте Настройки → Мобильное управление, разрешите подключение и нажмите «Новый QR-код».",
                                    "Join your home Wi-Fi. On your PC open Settings → Mobile control, enable access and select New QR code."))
                                if (scanning) Scanner(ru, { scanning = false; model.pair(it) }, { scanning = false })
                                else Action(t("Сканировать QR-код", "Scan QR code"), !state.working) { scanning = true }
                            }
                            board != null -> Overview(board, ru, state.working, model::execute)
                            else -> if (state.problem == null) Text(t("Подключение…", "Connecting…"))
                        }
                    }
                }
                if (forget) Confirm(t("Забыть компьютер?", "Forget PC?"), t("Забыть", "Forget"),
                    t("Отмена", "Cancel"), true, { forget = false }, {
                        forget = false; settings = false; model.forget()
                    }) {
                    Text(t("Для нового сопряжения отзовите доступ в настройках на ПК.",
                        "Revoke access in the PC settings before pairing again."))
                }
            }
        }
    }
}
