package io.runpod.remote

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog

val Purple = Color(0xFF7D4BE0)
val Green = Color(0xFF41BE7E)
val Amber = Color(0xFFE6B051)
val Danger = Color(0xFF97394A)
val palette @Composable get() = MaterialTheme.colorScheme
val muted @Composable get() = palette.onSurface.copy(alpha = 0.72f)

@Composable
fun RunPodTheme(dark: Boolean, content: @Composable () -> Unit) {
    val colors = if (dark) darkColorScheme(
        background = Color(0xFF14131E), surface = Color(0xFF1F1E2C),
        outline = Color(0xFF3A364C), surfaceVariant = Color(0xFF2A283A),
        onSurface = Color(0xFFEFECFA), onBackground = Color(0xFFEFECFA), primary = Purple
    ) else lightColorScheme(
        background = Color(0xFFF5F3FA), surface = Color.White,
        outline = Color(0xFFD8D2E7), surfaceVariant = Color(0xFFECE8F5),
        onSurface = Color(0xFF211C2F), onBackground = Color(0xFF211C2F), primary = Purple
    )
    val scale = Typography()
    MaterialTheme(colorScheme = colors, typography = Typography(
        bodyLarge = scale.bodyLarge.copy(fontSize = 15.sp, lineHeight = 21.sp),
        labelLarge = scale.labelLarge.copy(fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    ), content = content)
}

@Composable
fun Panel(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Surface(modifier.fillMaxWidth(), shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, palette.outline)) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(7.dp), content = content)
    }
}

@Composable
fun Action(label: String, enabled: Boolean = true, color: Color = Purple, run: () -> Unit) {
    Button(onClick = run, enabled = enabled, shape = RoundedCornerShape(7.dp),
        colors = ButtonDefaults.buttonColors(containerColor = color, contentColor = Color.White),
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text(label) }
}

@Composable
fun Metric(label: String, value: String, detail: String, modifier: Modifier = Modifier) {
    Panel(modifier) {
        Text(label, fontSize = 13.sp, color = muted)
        Text(value, fontSize = 25.sp, lineHeight = 29.sp, fontWeight = FontWeight.Bold)
        Text(detail, fontSize = 12.sp, lineHeight = 16.sp, color = muted)
    }
}

@Composable
fun Picker(label: String, items: List<String>, index: Int, enabled: Boolean, select: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Text(label, fontSize = 13.sp, color = muted)
    Box {
        OutlinedButton(onClick = { open = true }, enabled = enabled && items.isNotEmpty(),
            shape = RoundedCornerShape(7.dp), border = BorderStroke(1.dp, palette.outline),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = palette.onSurface),
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
            Text(items.getOrNull(index) ?: "—", Modifier.weight(1f))
            Text(" ▾")
        }
        DropdownMenu(expanded = open && enabled, onDismissRequest = { open = false },
            containerColor = palette.surface) {
            items.forEachIndexed { i, item ->
                DropdownMenuItem(text = { Text(item) }, onClick = { open = false; select(i) })
            }
        }
    }
}

@Composable
fun Confirm(title: String, accept: String, cancel: String, danger: Boolean,
            dismiss: () -> Unit, submit: () -> Unit, details: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismissRequest = dismiss) {
        Surface(shape = RoundedCornerShape(12.dp), border = BorderStroke(1.dp, palette.outline)) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(title, fontSize = 24.sp, lineHeight = 28.sp, fontWeight = FontWeight.Bold)
                details()
                Action(accept, color = if (danger) Danger else Purple, run = submit)
                TextButton(onClick = dismiss, modifier = Modifier.fillMaxWidth()) {
                    Text(cancel, color = palette.onSurface)
                }
            }
        }
    }
}
