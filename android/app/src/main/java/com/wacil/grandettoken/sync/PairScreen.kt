package com.wacil.grandettoken.sync

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

@Composable
internal fun PairScreen(
    state: SyncUiState,
    onJoin: (String, () -> Unit) -> Unit,
    updateAvailable: Boolean,
    onUpdateSkipped: () -> Unit,
) {
    var code by rememberSaveable { mutableStateOf("") }
    var scanHint by rememberSaveable { mutableStateOf("") }
    var scanError by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(state.loading, state.error) {
        if (!state.loading && !state.error.isNullOrBlank()) {
            scanHint = ""
            scanError = false
        }
    }
    val context = LocalContext.current
    val version = remember(context) { versionLabel(context) }
    var showAbout by remember { mutableStateOf(false) }
    val hasCamera = remember(context) {
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)
    }
    val scanOptions = remember {
        ScanOptions().apply {
            setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            setPrompt("对准电脑端「当前同步码」下的二维码")
            setBeepEnabled(false)
            setOrientationLocked(false)
            setBarcodeImageEnabled(false)
        }
    }
    val scanLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
        when (val outcome = interpretPairingScan(result.contents)) {
            is ScanOutcome.Accepted -> {
                code = outcome.code
                scanError = false
                if (!state.loading) {
                    scanHint = "已识别二维码，正在校验加入…"
                    onJoin(outcome.code) { code = ""; scanHint = "" }
                } else {
                    scanHint = "已读取二维码，点「加入」完成连接。"
                }
            }
            is ScanOutcome.Rejected -> {
                scanError = true
                scanHint = outcome.message
            }
        }
    }
    val cameraPermission = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) scanLauncher.launch(scanOptions)
        else {
            scanError = true
            scanHint = "未获得相机权限，可继续手动输入同步码。"
        }
    }
    val startScan = {
        when {
            !hasCamera -> {
                scanError = true
                scanHint = "此设备没有可用相机，请手动输入同步码。"
            }
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED -> scanLauncher.launch(scanOptions)
            else -> cameraPermission.launch(Manifest.permission.CAMERA)
        }
    }
    val pasteCode = {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        val clip = cm?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()?.trim()
        if (!clip.isNullOrEmpty()) {
            code = clip
            scanError = false
            scanHint = "已粘贴剪贴板内容。"
        } else {
            scanError = true
            scanHint = "剪贴板为空。"
        }
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Canvas)
            .statusBarsPadding()
            .navigationBarsPadding()
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Spacer(Modifier.height(14.dp))
        Text("加入同步组", fontSize = 24.sp, fontWeight = FontWeight.Bold, color = Tx)
        Text(
            "手机只读。在电脑端「设置 → 同步到手机」点「显示同步码」,用相机扫二维码或手动粘贴。",
            color = Tx2,
            fontSize = 13.sp,
            lineHeight = 20.sp,
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = startScan,
                enabled = !state.loading,
                border = BorderStroke(1.dp, Line2),
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text("扫描二维码", color = Tx)
            }
            OutlinedButton(
                onClick = pasteCode,
                enabled = !state.loading,
                border = BorderStroke(1.dp, Line2),
                shape = RoundedCornerShape(10.dp),
            ) {
                Text("粘贴", color = Tx2)
            }
            if (code.isNotEmpty()) {
                OutlinedButton(
                    onClick = { code = ""; scanHint = ""; scanError = false },
                    enabled = !state.loading,
                    border = BorderStroke(1.dp, Line2),
                    shape = RoundedCornerShape(10.dp),
                ) {
                    Text("清空", color = Tx3)
                }
            }
        }
        OutlinedTextField(
            value = code,
            onValueChange = { code = it; scanHint = ""; scanError = false },
            enabled = !state.loading,
            label = { Text("同步码") },
            placeholder = { Text("GT1.…") },
            singleLine = false,
            maxLines = 4,
            modifier = Modifier.fillMaxWidth(),
        )
        if (scanHint.isNotBlank()) {
            Text(scanHint, color = if (scanError) Bad else Tx3, fontSize = 12.sp, lineHeight = 18.sp)
        }
        Button(
            onClick = { onJoin(code) { code = ""; scanHint = "" } },
            enabled = !state.loading && code.isNotBlank(),
            shape = RoundedCornerShape(10.dp),
            colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = OnAccent),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(if (state.loading) "正在校验…" else "加入", fontWeight = FontWeight.SemiBold)
        }
        state.error?.let {
            Text(it, color = Bad, fontSize = 12.sp, lineHeight = 18.sp)
        }
        Card(
            colors = CardDefaults.cardColors(containerColor = Surface1),
            border = CardBorder,
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text("匿名模式", color = Ok, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                Text(
                    "不登录 GitHub 也能用:前台 5 分钟、后台 15 分钟起。加入后可登录 GitHub 提速到 60 秒;二维码只在本机解析,不上传图像。",
                    color = Tx3,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
            }
        }
        Text(
            "同步码包含解密密钥,请勿分享。手机不会上传任何渠道密钥。",
            color = Tx3,
            fontSize = 11.sp,
            lineHeight = 16.sp,
        )
        TextButton(
            onClick = { showAbout = true },
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                if (updateAvailable) "发现更新 · 关于与更新" else "关于与更新",
                color = if (updateAvailable) Accent else Tx3,
                fontSize = 11.sp,
            )
        }
    }
    if (showAbout) UpdateDialog(version, { showAbout = false }, onUpdateSkipped)
}
