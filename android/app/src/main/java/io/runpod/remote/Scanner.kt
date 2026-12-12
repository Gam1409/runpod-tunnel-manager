package io.runpod.remote

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

private fun decode(image: ImageProxy): String? {
    val y = image.planes[0]
    val bytes = ByteArray(y.buffer.remaining())
    y.buffer.get(bytes)
    val pixels = PlanarYUVLuminanceSource(bytes, y.rowStride, image.height,
        0, 0, image.width, image.height, false)
    return try {
        QRCodeReader().decode(BinaryBitmap(HybridBinarizer(pixels))).text
    } catch (_: ReaderException) { null }
}

@Composable
fun Scanner(ru: Boolean, scanned: (String) -> Unit, cancel: () -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    var granted by remember { mutableStateOf(context.checkSelfPermission(Manifest.permission.CAMERA) ==
        PackageManager.PERMISSION_GRANTED) }
    var failed by remember { mutableStateOf(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted = it }
    LaunchedEffect(Unit) { if (!granted) permission.launch(Manifest.permission.CAMERA) }
    if (granted && !failed) {
        val preview = remember { PreviewView(context) }
        AndroidView(factory = { preview }, modifier = Modifier.fillMaxWidth().aspectRatio(1f))
        DisposableEffect(owner) {
            val main = ContextCompat.getMainExecutor(context)
            val executor = Executors.newSingleThreadExecutor()
            val active = AtomicBoolean(true)
            val camera = ProcessCameraProvider.getInstance(context)
            var provider: ProcessCameraProvider? = null
            camera.addListener({
                if (active.get()) runCatching {
                    val source = camera.get()
                    provider = source
                    val display = Preview.Builder().build().apply { setSurfaceProvider(preview.surfaceProvider) }
                    val reader = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
                    reader.setAnalyzer(executor) { image ->
                        try {
                            val value = decode(image)
                            if (value != null) main.execute {
                                if (active.compareAndSet(true, false)) scanned(value)
                            }
                        } finally { image.close() }
                    }
                    val selector = if (source.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA))
                        CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA
                    source.bindToLifecycle(owner, selector, display, reader)
                }.onFailure { failed = true }
            }, main)
            onDispose {
                active.set(false)
                provider?.unbindAll()
                executor.shutdown()
            }
        }
    } else {
        Text(if (ru) "Для сканирования нужен доступ к камере." else "Camera access is required to scan.")
    }
    TextButton(onClick = cancel) { Text(if (ru) "Отмена" else "Cancel") }
}
