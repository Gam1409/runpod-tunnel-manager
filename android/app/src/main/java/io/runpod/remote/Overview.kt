package io.runpod.remote

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale

private fun money(n: Double) = "$" + String.format(Locale.US, "%.2f", n)

@Composable
fun Overview(s: Dashboard, ru: Boolean, working: Boolean, send: (Command) -> Unit) {
    fun t(r: String, e: String) = if (ru) r else e
    val enabled = !working && !s.busy && s.hasKey
    val editable = enabled && !s.locked
    var podId by remember(s.selected, s.locked) { mutableStateOf(s.selected) }
    var index by remember(s.profile, s.locked) { mutableIntStateOf(s.profile) }
    val pod = s.pods.find { it.id == podId }
    val profile = s.profiles.getOrNull(index)
    var expanded by remember { mutableStateOf(true) }
    var confirmation by remember(s.revision) { mutableStateOf<Command?>(null) }
    val cancel = t("Отмена", "Cancel")
    val hourly = if (s.loaded) money(s.hourly) else "—"
    val estimate = if (s.balance != null && s.hourly > 0) {
        "~" + String.format(Locale.US, "%.1f", s.balance / s.hourly) + t(" ч без хранения", " h compute")
    } else t("Только вычисления", "Compute only")

    Text(t("Обзор", "Overview"), fontSize = 27.sp, lineHeight = 32.sp, fontWeight = FontWeight.Bold)
    BoxWithConstraints {
        val balanceTitle = t("Баланс аккаунта", "Account balance")
        val balance = s.balance?.let(::money) ?: "—"
        val prepaid = t("RunPod, предоплата", "RunPod prepaid")
        val rate = t("Расходы в час", "Compute / hour")
        if (maxWidth < 310.dp) Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
            Metric(balanceTitle, balance, prepaid)
            Metric(rate, hourly, estimate)
        } else Row(horizontalArrangement = Arrangement.spacedBy(9.dp), modifier = Modifier.height(IntrinsicSize.Min)) {
            Metric(balanceTitle, balance, prepaid, Modifier.weight(1f).fillMaxHeight())
            Metric(rate, hourly, estimate, Modifier.weight(1f).fillMaxHeight())
        }
    }
    if (s.balance != null && s.balance < 2) Text(t("Низкий баланс. Проверьте активные Pods.", "Low balance. Check running Pods."))
    val status = when {
        s.approval != null -> t("Проверка SSH", "Verify SSH")
        s.connected -> t("SSH активен", "SSH active")
        s.connecting -> t("Подключение", "Connecting")
        else -> t("Отключено", "Disconnected")
    }
    val count = "${s.health.count { it }}/${profile?.tunnels?.size ?: 0}"
    Metric(t("Подключение", "Connection"), status, count + t(" проверок пройдено", " checks passed"))
    if (!s.hasKey) Text(t("Сохраните API-ключ в настройках на ПК.", "Save your API key on the PC."))
    if (s.issue != null) Text(when (s.issue) {
        "start" -> t("Ошибка запуска. Проверьте тариф и статус Pod.", "Start failed. Verify rate and status.")
        "refresh" -> t("Данные устарели. Не удалось обновить Pods.", "Stale data. Pod refresh failed.")
        "ssh" -> t("Ошибка SSH. Проверьте журнал на ПК.", "SSH error. Check the PC journal.")
        else -> t("Проверьте статус Pod и журнал на ПК.", "Check Pod status and PC journal.")
    })

    Panel {
        Row {
            Text(t("Подключение", "Connection"), Modifier.weight(1f).padding(top = 12.dp),
                fontSize = 18.sp, fontWeight = FontWeight.Bold)
            TextButton(onClick = { send(Command("refresh", s.revision)) },
                enabled = enabled && !s.connecting && s.approval == null) {
                Text(if (s.busy) t("Ожидание…", "Waiting…") else t("Обновить", "Refresh"), color = muted)
            }
        }
        Picker(t("Облачный Pod", "Cloud Pod"), s.pods.map { "${it.name} · ${it.id}" },
            s.pods.indexOf(pod), editable) { podId = s.pods[it].id }
        if (pod != null) Text("${pod.status} · " + money(pod.cost) + t("/ч", "/h"), fontSize = 13.sp)
        else Text(t("Нет выбранного Pod", "No Pod selected"), color = muted)
        Picker(t("Профиль туннелей", "Tunnel profile"), s.profiles.map { it.name }, index, editable) { index = it }
        when {
            s.connected || s.connecting -> {
                Action(t("Отключить туннели", "Disconnect tunnels"), !working && !s.busy) {
                    send(Command("tunnels/disconnect", s.revision, s.selected))
                }
                Text(t("Отключение не останавливает оплату Pod.", "Disconnecting does not stop Pod billing."), color = muted, fontSize = 12.sp)
            }
            pod?.status == "EXITED" -> Action(t("Запустить Pod…", "Start Pod…"), editable && pod.canStart) {
                confirmation = Command("pods/start", s.revision, pod.id, rate = pod.cost)
            }
            else -> Action(t("Подключиться", "Connect"), editable && pod?.status == "RUNNING" && profile?.valid == true) {
                send(Command("tunnels/connect", s.revision, podId, profile = index))
            }
        }
        val setup = s.sshSetup?.takeIf { it.pod == podId && it.profile == index }
        val blocked = when {
            !s.supportsSshSetup -> t("Обновите приложение Windows до версии 0.6.0 или новее.", "Update the Windows app to 0.6.0 or later.")
            pod?.status != "RUNNING" -> t("Для настройки SSH запустите Pod.", "Start the Pod to configure SSH.")
            s.locked -> t("Перед настройкой SSH отключите туннели.", "Disconnect tunnels before SSH setup.")
            !pod.directPort -> t("В RunPod откройте TCP-порт 22 и обновите список.", "Expose TCP port 22 in RunPod and refresh.")
            profile?.hasSavedKey != true -> t("Назначьте профилю сохранённый SSH-ключ на ПК.", "Assign a saved SSH key to this profile on the PC.")
            else -> null
        }
        OutlinedButton(
            onClick = { confirmation = Command("ssh/configure", s.revision, podId, profile = index, method = "exec") },
            enabled = editable && blocked == null,
            shape = RoundedCornerShape(7.dp),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = palette.onSurface),
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
        ) { Text(t("Настроить SSH…", "Configure SSH…")) }
        val message = when (setup?.status) {
            "running" -> t("ПК настраивает SSH…", "The PC is configuring SSH…")
            "done" -> t("SSH настроен. Подключитесь и проверьте отпечаток.", "SSH configured. Connect and verify the fingerprint.")
            "unconfirmed" -> t("Настройка не подтверждена. Перед повтором проверьте Pod и журнал на ПК.", "Setup unconfirmed. Check the Pod and PC journal before retrying.")
            else -> blocked
        }
        if (message != null) Text(message, color = muted, fontSize = 13.sp)
    }

    Panel {
        TextButton(onClick = { expanded = !expanded }, modifier = Modifier.fillMaxWidth()) {
            Text((if (expanded) "▾  " else "▸  ") + t("Туннели", "Tunnels"), Modifier.weight(1f),
                color = palette.onSurface, fontSize = 18.sp)
            Text(count, color = muted)
        }
        if (expanded) profile?.tunnels?.forEachIndexed { i, tunnel ->
            val ok = s.health.getOrNull(i)
            Row {
                Text("●  ", color = when (ok) { true -> Green; false -> Amber; null -> muted })
                Text(tunnel.name, Modifier.weight(1f))
                Text("${tunnel.local} → ${tunnel.remote}", fontFamily = FontFamily.Monospace, fontSize = 14.sp)
            }
        }
    }
    if (pod?.status == "RUNNING") {
        Action(t("Остановить Pod…", "Stop Pod…"), enabled && !s.connecting && s.approval == null, Danger) {
            confirmation = Command("pods/stop", s.revision, pod.id)
        }
    }
    confirmation?.takeIf { it.action == "ssh/configure" }?.let { cmd ->
        Confirm(t("Настроить SSH?", "Configure SSH?"), t("Настроить SSH", "Configure SSH"),
            cancel, false, { confirmation = null }, {
                confirmation = null
                send(cmd)
            }) {
            Text("${pod?.name} · ${cmd.pod}")
            Text(t("Профиль", "Profile") + " · ${profile?.name}")
            Text(t("Приложение на ПК установит или настроит SSH-сервер в выбранном Pod через RunPod Exec и добавит публичный ключ профиля.",
                "The PC app will install or configure the SSH server in this Pod via RunPod Exec and add the profile’s public key."))
            if (pod?.hasGateway == true) {
                Text(t("Если Exec недоступен, можно выбрать SSH Gateway.", "If Exec is unavailable, you can use SSH Gateway."), color = muted)
                OutlinedButton(onClick = {
                    confirmation = null
                    send(cmd.copy(method = "gateway"))
                }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(7.dp)) {
                    Text(t("Настроить через Gateway", "Configure via Gateway"), color = palette.onSurface)
                }
            }
        }
    }
    confirmation?.takeIf { it.action == "pods/start" || it.action == "pods/stop" }?.let { cmd ->
        val start = cmd.action == "pods/start"
        val title = if (start) t("Запустить Pod", "Start Pod") else t("Остановить Pod", "Stop Pod")
        Confirm("$title?", title, cancel, !start, { confirmation = null }, {
            confirmation = null
            send(cmd)
        }) {
            Text("${pod?.name}\nID: ${cmd.pod}")
            if (start) {
                Metric(t("Стоимость в час", "Hourly rate"), "$" + cmd.rate.toString(),
                    t("Баланс ", "Balance ") + (s.balance?.let(::money) ?: "—"))
                Text(t("Оплата вычислений возобновится. Доступность GPU определяет RunPod. После запуска подключите туннели отдельно.",
                    "Compute billing resumes. GPU availability depends on RunPod. Connect tunnels separately after startup."))
            } else {
                Text(t("Туннели отключатся. Данные диска контейнера могут быть удалены. Хранение может оставаться платным.",
                    "Tunnels will disconnect. Container data may be erased. Storage charges may continue."))
            }
        }
    }
    s.approval?.takeIf { enabled }?.let { trust ->
        fun decide(action: String) = send(Command(action, s.revision, trust.pod, fingerprint = trust.fingerprint))
        Confirm(if (trust.previous != null) t("Ключ SSH изменился", "SSH key changed")
            else t("Проверка SSH-хоста", "Verify SSH host"),
            t("Доверять и подключиться", "Trust and connect"), cancel, false,
            { decide("ssh/reject") }, { decide("ssh/approve") }) {
            Text("Pod: ${trust.pod}\n${trust.endpoint}")
            SelectionContainer {
                Column {
                    trust.previous?.let {
                        Text(t("Прежний отпечаток", "Previous fingerprint"), color = muted)
                        Text(it, fontFamily = FontFamily.Monospace, fontSize = 14.sp)
                    }
                    Text(t("Новый отпечаток Ed25519", "New Ed25519 fingerprint"), color = muted)
                    Text(trust.fingerprint, fontFamily = FontFamily.Monospace, fontSize = 14.sp)
                }
            }
            Text(t("Сверьте отпечаток через доверенный канал. Неожиданная смена ключа может означать атаку.",
                "Verify through a trusted channel. An unexpected key change may indicate an attack."))
        }
    }
}
