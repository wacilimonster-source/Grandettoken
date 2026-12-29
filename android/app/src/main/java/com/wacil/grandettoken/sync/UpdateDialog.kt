package com.wacil.grandettoken.sync

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogProperties
import com.wacil.grandettoken.sync.update.AndroidUpdateRepository
import com.wacil.grandettoken.sync.update.UpdateArtifact
import com.wacil.grandettoken.sync.update.UpdateCheckException
import com.wacil.grandettoken.sync.update.UpdateCheckResult
import com.wacil.grandettoken.sync.update.UpdatePayload
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.text.SimpleDateFormat
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Date
import java.util.Locale

@Composable
internal fun UpdateDialog(
    version: String,
    onDismiss: () -> Unit,
    onSkipped: () -> Unit,
) {
    val context = LocalContext.current
    val prefs = remember(context) { context.getSharedPreferences("grandettoken_update", Context.MODE_PRIVATE) }
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf("正在检查更新…") }
    var busy by remember { mutableStateOf(true) }
    var update by remember { mutableStateOf<Pair<UpdatePayload, UpdateArtifact>?>(null) }
    var downloadedApk by remember { mutableStateOf<File?>(null) }
    var failedCode by remember { mutableStateOf<String?>(null) }
    val progressFlow = remember { MutableStateFlow<Pair<Long, Long>?>(null) }
    val progress by progressFlow.collectAsState()
    var downloadJob by remember { mutableStateOf<Job?>(null) }
    var confirmMobile by remember { mutableStateOf(false) }
    var pendingMobileDownload by remember { mutableStateOf<Pair<UpdatePayload, UpdateArtifact>?>(null) }

    suspend fun checkLatest() {
        busy = true
        failedCode = null
        status = "正在检查更新…"
        val now = System.currentTimeMillis()
        prefs.edit().putLong("lastAttempt", now).apply()
        try {
            when (val result = withContext(Dispatchers.IO) { AndroidUpdateRepository.check(context) }) {
                UpdateCheckResult.UpToDate -> {
                    prefs.edit().putLong("lastSuccessfulCheck", now).apply()
                    update = null
                    downloadedApk = null
                    status = "已是最新版本"
                }
                is UpdateCheckResult.Available -> {
                    prefs.edit().putLong("lastSuccessfulCheck", now).apply()
                    update = result.payload to result.artifact
                    downloadedApk = null
                    status = "发现新版本 ${result.payload.versionName}"
                }
            }
        } catch (e: Exception) {
            failedCode = (e as? UpdateCheckException)?.code ?: "UPDATE_CHECK_FAILED"
            status = updateFailText(failedCode, downloading = false)
        } finally {
            busy = false
        }
    }

    fun startDownload(target: Pair<UpdatePayload, UpdateArtifact>) {
        downloadJob?.cancel()
        downloadedApk = null
        failedCode = null
        progressFlow.value = 0L to target.second.sizeBytes
        downloadJob = scope.launch {
            busy = true
            status = "正在下载并验证 APK…"
            try {
                downloadedApk = withContext(Dispatchers.IO) {
                    AndroidUpdateRepository.downloadAndVerify(
                        context,
                        target.first,
                        target.second,
                    ) { read, total ->
                        progressFlow.value = read to total
                    }
                }
                status = "下载和验证完成"
            } catch (_: CancellationException) {
                status = "已取消下载"
            } catch (e: Exception) {
                failedCode = (e as? UpdateCheckException)?.code ?: "UPDATE_DOWNLOAD_FAILED"
                status = updateFailText(failedCode, downloading = true)
            } finally {
                busy = false
                downloadJob = null
                progressFlow.value = null
            }
        }
    }

    fun requestDownload() {
        val target = update ?: return
        if (isMetered(context)) {
            pendingMobileDownload = target
            confirmMobile = true
        } else {
            startDownload(target)
        }
    }

    LaunchedEffect(Unit) { checkLatest() }

    val downloading = downloadJob != null
    AlertDialog(
        onDismissRequest = { if (!downloading) onDismiss() },
        containerColor = Surface1,
        properties = DialogProperties(
            dismissOnClickOutside = !downloading,
            dismissOnBackPress = !downloading,
        ),
        title = { Text("关于与更新", color = Tx) },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 360.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("当前版本 $version", color = Tx2, fontSize = 12.sp)
                Text(status, color = if (failedCode == null) Tx else Bad, fontSize = 12.sp)
                update?.let { (payload, artifact) ->
                    Text("发布时间: ${formatPublishedAt(payload.publishedAt)}", color = Tx3, fontSize = 10.sp)
                    Text("APK 大小: ${formatBytes(artifact.sizeBytes)}", color = Tx3, fontSize = 10.sp)
                    if (payload.notes.isNotBlank()) {
                        Text(payload.notes, color = Tx2, fontSize = 11.sp, lineHeight = 16.sp)
                    }
                }
                progress?.let { (read, total) ->
                    LinearProgressIndicator(
                        progress = { if (total > 0) read.toFloat() / total else 0f },
                        modifier = Modifier.fillMaxWidth(),
                        color = Accent,
                        trackColor = Surface3,
                    )
                    Text(
                        "${formatBytes(read)} / ${formatBytes(total)}",
                        color = Tx3,
                        fontSize = 10.sp,
                        style = TabularNumStyle,
                    )
                }
                if (downloadedApk != null) {
                    Text("下载与安全校验完成。点击安装后由 Android 系统确认。", color = Ok, fontSize = 11.sp)
                }
                if (failedCode == "UPDATE_CERT_NOT_CONFIGURED") {
                    Text("当前安装包没有配置可信签名证书,请安装官方发布版后再检查更新。", color = Tx3, fontSize = 10.sp)
                }
            }
        },
        confirmButton = {
            when {
                busy && downloadJob != null -> TextButton(onClick = { downloadJob?.cancel() }) {
                    Text("取消下载")
                }
                busy -> TextButton(onClick = {}, enabled = false) { Text("请稍候…") }
                update != null && downloadedApk == null -> TextButton(onClick = { requestDownload() }) {
                    Text("下载更新")
                }
                downloadedApk != null -> TextButton(onClick = {
                    try {
                        if (!AndroidUpdateRepository.canInstallPackages(context)) {
                            status = "请在系统弹窗允许 Grandettoken Sync 安装,然后返回点「安装更新」。"
                            AndroidUpdateRepository.requestInstallPermission(context)
                        } else {
                            update?.first?.let { payload ->
                                AndroidUpdateRepository.markInstalling(context, payload.versionCode, downloadedApk!!)
                            }
                            AndroidUpdateRepository.installApk(context, downloadedApk!!)
                            status = "已交给 Android 安装器,请在系统界面确认。"
                        }
                    } catch (_: Exception) {
                        status = "无法打开系统安装器,请稍后重试。"
                    }
                }) { Text("安装更新") }
                else -> TextButton(onClick = { scope.launch { checkLatest() } }) { Text("重新检查") }
            }
        },
        dismissButton = {
            if (!downloading) {
                Row {
                    if (update != null) {
                        TextButton(onClick = {
                            prefs.edit().putLong("skippedVersionCode", update!!.first.versionCode).apply()
                            onSkipped()
                            onDismiss()
                        }) { Text("跳过此版本") }
                    }
                    TextButton(onClick = onDismiss) { Text("稍后") }
                }
            }
        },
    )

    if (confirmMobile) {
        val target = pendingMobileDownload
        AlertDialog(
            onDismissRequest = { confirmMobile = false },
            containerColor = Surface1,
            title = { Text("使用移动数据下载？", color = Tx) },
            text = {
                Text(
                    "当前网络可能是移动数据,APK 约 ${formatBytes(target?.second?.sizeBytes ?: 0L)}。下载会消耗流量。",
                    color = Tx2,
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmMobile = false
                    target?.let { startDownload(it) }
                    pendingMobileDownload = null
                }) { Text("继续下载") }
            },
            dismissButton = {
                TextButton(onClick = {
                    confirmMobile = false
                    pendingMobileDownload = null
                }) { Text("取消") }
            },
        )
    }
}

internal fun formatUpdateCheck(epochMillis: Long): String = if (epochMillis <= 0L) {
    "尚未成功检查"
} else {
    SimpleDateFormat("MM-dd HH:mm", Locale.getDefault()).format(Date(epochMillis))
}

internal fun formatPublishedAt(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return "—"
    return runCatching {
        OffsetDateTime.parse(trimmed)
            .atZoneSameInstant(ZoneId.systemDefault())
            .format(DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm"))
    }.getOrElse {
        trimmed.replace('T', ' ').removeSuffix("Z")
    }
}

private fun isMetered(context: Context): Boolean {
    val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
        ?: return false
    val network = cm.activeNetwork ?: return false
    val caps = cm.getNetworkCapabilities(network) ?: return false
    return !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
}

private fun formatBytes(sizeBytes: Long): String = when {
    sizeBytes >= 1024L * 1024L -> String.format(Locale.getDefault(), "%.1f MB", sizeBytes / (1024.0 * 1024.0))
    sizeBytes >= 1024L -> String.format(Locale.getDefault(), "%.0f KB", sizeBytes / 1024.0)
    else -> "$sizeBytes B"
}

private fun updateFailText(code: String?, downloading: Boolean): String {
    val reason = when (code) {
        "UPDATE_NETWORK_ERROR" -> "连不上更新服务器,检查网络后重试"
        "UPDATE_SIGNATURE_INVALID", "UPDATE_KEY_INVALID", "UPDATE_KEY_UNKNOWN" -> "签名校验没过,安装包可能不完整"
        "UPDATE_APK_HASH_MISMATCH", "UPDATE_HASH_INVALID" -> "安装包哈希校验没过"
        "UPDATE_CERT_NOT_CONFIGURED" -> "签名证书未配置,见下方说明"
        "UPDATE_HOST_NOT_TRUSTED" -> "下载地址不受信任"
        "UPDATE_NO_COMPATIBLE_APK", "UPDATE_UNSUPPORTED_SDK", "UPDATE_ABI_UNSUPPORTED" -> "没有适配本机的安装包"
        "UPDATE_STORAGE_ERROR" -> "本机存储不可用"
        "UPDATE_MANIFEST_INVALID", "UPDATE_MANIFEST_EMPTY", "UPDATE_PAYLOAD_INVALID", "UPDATE_SCHEMA_UNSUPPORTED" -> "更新清单格式不对"
        else -> "稍后再试"
    }
    return if (downloading) "下载或校验没成: $reason" else "检查更新没成: $reason"
}
