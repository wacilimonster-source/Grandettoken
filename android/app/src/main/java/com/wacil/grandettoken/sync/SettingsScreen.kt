package com.wacil.grandettoken.sync

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.wacil.grandettoken.sync.widget.WidgetConfigActivity
import com.wacil.grandettoken.sync.widget.WidgetStore
import com.wacil.grandettoken.sync.widget.WidgetUpdater

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SettingsScreen(
    state: SyncUiState,
    viewModel: SyncViewModel,
    modifier: Modifier = Modifier,
    updateAvailable: Boolean,
    onUpdateSkipped: () -> Unit,
) {
    var confirmLogout by remember { mutableStateOf(false) }
    var confirmClearCache by remember { mutableStateOf(false) }
    var confirmDisconnectGh by remember { mutableStateOf(false) }
    var showLogin by remember { mutableStateOf(false) }
    var showAbout by remember { mutableStateOf(false) }
    var updateRevision by remember { mutableIntStateOf(0) }
    val context = LocalContext.current
    val version = remember(context) { versionLabel(context) }
    val prefs = remember(context) {
        context.getSharedPreferences("grandettoken_update", Context.MODE_PRIVATE)
    }
    var autoCheck by remember { mutableStateOf(prefs.getBoolean("autoCheck", true)) }
    var notifyMaster by remember { mutableStateOf(NotificationHelper.enabled(context)) }
    var notifyPermissionDenied by remember { mutableStateOf(false) }
    var notifyBalance by remember { mutableStateOf(NotificationHelper.typeEnabled(context, "balance")) }
    var notifyStale by remember { mutableStateOf(NotificationHelper.typeEnabled(context, "stale")) }
    var notifyFailure by remember { mutableStateOf(NotificationHelper.typeEnabled(context, "failure")) }
    val notifyPermission = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        notifyMaster = granted
        notifyPermissionDenied = !granted
        NotificationHelper.setEnabled(context, granted)
        if (granted) NotificationHelper.ensureChannel(context)
    }
    val widgetLifecycle = LocalLifecycleOwner.current
    var widgetRevision by remember { mutableIntStateOf(0) }
    DisposableEffect(widgetLifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) widgetRevision++
        }
        widgetLifecycle.lifecycle.addObserver(observer)
        onDispose { widgetLifecycle.lifecycle.removeObserver(observer) }
    }
    val hasNotifyPermission = remember(widgetRevision, notifyMaster) {
        NotificationHelper.permissionGranted(context)
    }
    val widgets = remember(widgetRevision) { WidgetStore.list(context) }
    val info = state.group
    Scaffold(
        modifier = modifier,
        containerColor = Canvas,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            TopAppBar(
                title = { Text("设置", fontSize = 17.sp, fontWeight = FontWeight.SemiBold) },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Surface1,
                    titleContentColor = Tx,
                ),
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .padding(padding)
                .fillMaxSize(),
            contentPadding = PaddingValues(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            item { SectionTitle("同步组") }
            item {
                SettingsCard {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("已加入同步组", color = Tx, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                        Spacer(Modifier.weight(1f))
                        Text("端到端加密", color = Ok, fontSize = 11.sp)
                    }
                    DetailRow("中继", info?.relayId?.take(10)?.plus("…") ?: "—")
                    DetailRow("密钥代数", info?.keyEpoch?.toString() ?: "—")
                    DetailRow("上次刷新", if (state.lastRefresh > 0) relativeTime(state.lastRefresh) else "—")
                    DetailRow("数据源", "${state.merged?.sources ?: 0} 个")
                    DetailRow("刷新模式", if (state.loggedIn) "GitHub 登录 · 60 秒" else "匿名 · 5 分钟")
                    HorizontalDivider(color = Line)
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = { showLogin = true },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = Accent,
                                contentColor = OnAccent,
                            ),
                            shape = RoundedCornerShape(9.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(
                                if (state.loggedIn) {
                                    viewModel.githubLogin()?.let { "GitHub · @$it" } ?: "已登录 GitHub"
                                } else {
                                    "登录 GitHub 提速"
                                },
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (state.loggedIn) {
                            TextButton(onClick = { confirmDisconnectGh = true }) {
                                Text("断开", color = Bad)
                            }
                        }
                    }
                }
            }
            item { SectionTitle("后台刷新") }
            item {
                SettingsCard {
                    Text("刷新间隔", color = Tx, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(15, 30, 60).forEach { m ->
                            val selected = state.backgroundMinutes == m
                            FilterChip(
                                selected = selected,
                                onClick = { viewModel.setBackgroundMinutes(m) },
                                label = { Text("$m 分钟", fontSize = 12.sp) },
                                colors = FilterChipDefaults.filterChipColors(
                                    containerColor = Surface2,
                                    labelColor = Tx2,
                                    selectedContainerColor = Accent.copy(alpha = 0.18f),
                                    selectedLabelColor = Accent,
                                ),
                                border = FilterChipDefaults.filterChipBorder(
                                    enabled = true,
                                    selected = selected,
                                    borderColor = Line,
                                    selectedBorderColor = Accent.copy(alpha = 0.45f),
                                ),
                            )
                        }
                    }
                    Text(
                        "Android 的定时任务最短 15 分钟;前台打开 App 时按匿名 5 分钟 / 登录 60 秒刷新。",
                        color = Tx3,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                    )
                }
            }
            if (!state.error.isNullOrBlank() || (state.merged?.failedSources?.isNotEmpty() == true)) {
                item { SectionTitle("诊断") }
                item {
                    SettingsCard {
                        state.error?.let {
                            Text(it, color = Bad, fontSize = 11.sp, lineHeight = 16.sp)
                        }
                        summarizeFailures(state.merged?.failedSources.orEmpty()).forEach {
                            Text(
                                "${it.count} 个来源未通过校验 · ${it.code}",
                                color = WarningText,
                                fontSize = 10.sp,
                            )
                        }
                        Text(
                            "最近成功读取 ${relativeTime(state.lastRefresh)};诊断不含同步密钥、GitHub token、余额、账号或写入者标识。",
                            color = Tx3,
                            fontSize = 10.sp,
                            lineHeight = 15.sp,
                        )
                    }
                }
            }
            item { SectionTitle("通知") }
            item {
                SettingsCard {
                    SettingsSwitchRow("开启通知", notifyMaster) { checked ->
                        if (!checked) {
                            notifyMaster = false
                            NotificationHelper.setEnabled(context, false)
                        } else if (NotificationHelper.permissionGranted(context)) {
                            notifyMaster = true
                            NotificationHelper.setEnabled(context, true)
                        } else if (Build.VERSION.SDK_INT >= 33 &&
                            ContextCompat.checkSelfPermission(
                                context,
                                Manifest.permission.POST_NOTIFICATIONS,
                            ) != PackageManager.PERMISSION_GRANTED
                        ) {
                            notifyPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
                        } else {
                            NotificationHelper.openSettings(context)
                        }
                    }
                    Text(
                        "余额偏低、数据超 2 小时未更新、连续 3 次同步失败时提醒;同一提醒 6 小时内不重复,不含余额或账号。",
                        color = Tx3,
                        fontSize = 10.sp,
                        lineHeight = 15.sp,
                    )
                    if (notifyMaster) {
                        HorizontalDivider(color = Line)
                        SettingsSwitchRow("余额提醒", notifyBalance) {
                            notifyBalance = it
                            NotificationHelper.setTypeEnabled(context, "balance", it)
                        }
                        SettingsSwitchRow("数据过期提醒", notifyStale) {
                            notifyStale = it
                            NotificationHelper.setTypeEnabled(context, "stale", it)
                        }
                        SettingsSwitchRow("同步失败提醒", notifyFailure) {
                            notifyFailure = it
                            NotificationHelper.setTypeEnabled(context, "failure", it)
                        }
                    }
                    if (!hasNotifyPermission && (notifyMaster || notifyPermissionDenied)) {
                        HorizontalDivider(color = Line)
                        Text("系统通知权限未开启，提醒不会送达。", color = Warn, fontSize = 11.sp)
                        TextButton(
                            onClick = { NotificationHelper.openSettings(context) },
                            contentPadding = PaddingValues(0.dp),
                        ) {
                            Text("打开系统通知设置", color = Accent, fontSize = 12.sp)
                        }
                    }
                }
            }
            item { SectionTitle("桌面小部件") }
            item {
                SettingsCard {
                    if (widgets.isEmpty()) {
                        Text(
                            "还没有添加桌面小部件。长按桌面 → 小部件 → Grandettoken Sync,选择 4×1 横条或 4×2 卡片。",
                            color = Tx2,
                            fontSize = 11.sp,
                            lineHeight = 17.sp,
                        )
                    } else {
                        widgets.forEach { widget ->
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        "${widget.kind.label} · #${widget.id}",
                                        color = Tx,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text(
                                        widget.selection.joinToString(" · ") { it.displayName }
                                            .ifBlank { "未选择条目" },
                                        color = Tx3,
                                        fontSize = 10.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                TextButton(
                                    onClick = {
                                        context.startActivity(
                                            Intent(context, WidgetConfigActivity::class.java)
                                                .putExtra(WidgetUpdater.EXTRA_APPWIDGET_ID, widget.id)
                                                .putExtra(WidgetUpdater.EXTRA_KIND, widget.kind.name)
                                                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                                        )
                                    },
                                    contentPadding = PaddingValues(horizontal = 8.dp),
                                ) {
                                    Text("编辑", color = Accent, fontSize = 11.sp)
                                }
                            }
                        }
                    }
                    Text(
                        "每一份小部件独立选择渠道和顺序;App 首页排序不会改变小部件。",
                        color = Tx3,
                        fontSize = 10.sp,
                        lineHeight = 15.sp,
                    )
                }
            }
            item { SectionTitle("关于") }
            item {
                SettingsCard {
                    DetailRow("当前版本", version)
                    SettingsSwitchRow("自动检查更新", autoCheck) {
                        autoCheck = it
                        prefs.edit().putBoolean("autoCheck", it).apply()
                    }
                    val lastCheckTs = remember(updateRevision) { prefs.getLong("lastSuccessfulCheck", 0L) }
                    DetailRow("最近检查", formatUpdateCheck(lastCheckTs))
                    if (updateAvailable) {
                        Text("发现新版本,点「检查更新」查看。", color = Accent, fontSize = 11.sp)
                    }
                    TextButton(
                        onClick = { showAbout = true },
                        contentPadding = PaddingValues(0.dp),
                    ) {
                        Text(
                            if (updateAvailable) "检查更新 · 有新版本" else "检查更新",
                            color = Accent,
                            fontSize = 13.sp,
                        )
                    }
                    Text(
                        "更新会先校验官方签名清单、APK 哈希和签名,再交给 Android 系统确认安装。",
                        color = Tx3,
                        fontSize = 10.sp,
                        lineHeight = 15.sp,
                    )
                }
            }
            item { SectionTitle("数据") }
            item {
                Card(
                    colors = CardDefaults.cardColors(containerColor = Surface1),
                    border = CardBorder,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(Modifier.padding(horizontal = 12.dp, vertical = 4.dp)) {
                        SettingsActionRow("清除本地缓存", Warn) { confirmClearCache = true }
                        HorizontalDivider(color = Line)
                        SettingsActionRow("退出同步组", Bad) { confirmLogout = true }
                    }
                }
            }
            item {
                Text(
                    "Grandettoken Sync · 开源 · 手机只读",
                    color = Tx3,
                    fontSize = 10.sp,
                    modifier = Modifier.padding(start = 2.dp),
                )
            }
            item { Spacer(Modifier.height(14.dp)) }
        }
    }

    if (confirmClearCache) {
        AlertDialog(
            onDismissRequest = { confirmClearCache = false },
            containerColor = Surface1,
            title = { Text("清除本地缓存？", color = Tx) },
            text = { Text("只删除本机缓存的合并结果和序号水位,不动电脑端和 GitHub 上的密文;下次刷新会重新读取。", color = Tx2) },
            confirmButton = {
                TextButton(onClick = {
                    confirmClearCache = false
                    viewModel.clearCache()
                    viewModel.refresh(true)
                    Toast.makeText(context, "已清除本地缓存，正在重新拉取", Toast.LENGTH_SHORT).show()
                }) { Text("清除", color = Warn) }
            },
            dismissButton = {
                TextButton(onClick = { confirmClearCache = false }) { Text("取消") }
            },
        )
    }
    if (confirmDisconnectGh) {
        AlertDialog(
            onDismissRequest = { confirmDisconnectGh = false },
            containerColor = Surface1,
            title = { Text("断开 GitHub 登录？", color = Tx) },
            text = { Text("断开后前台刷新会恢复为匿名 5 分钟间隔，不影响同步组与电脑端数据。", color = Tx2) },
            confirmButton = {
                TextButton(onClick = {
                    confirmDisconnectGh = false
                    viewModel.disconnectGitHub()
                    Toast.makeText(context, "已断开 GitHub 登录", Toast.LENGTH_SHORT).show()
                }) { Text("断开", color = Bad) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDisconnectGh = false }) { Text("取消") }
            },
        )
    }
    if (confirmLogout) {
        AlertDialog(
            onDismissRequest = { confirmLogout = false },
            containerColor = Surface1,
            title = { Text("退出同步组？", color = Tx) },
            text = { Text("会删除本机主密钥、缓存、后台任务和 GitHub 登录;GitHub 上的密文不会自动删除。需要重新扫码才能再次查看;重新扫另一个同步码即可更换同步组。", color = Tx2) },
            confirmButton = {
                TextButton(onClick = {
                    confirmLogout = false
                    viewModel.logout()
                }) { Text("退出", color = Bad) }
            },
            dismissButton = {
                TextButton(onClick = { confirmLogout = false }) { Text("取消") }
            },
        )
    }
    if (showLogin) {
        GitHubLoginDialog(viewModel, state) { showLogin = false }
    }
    if (showAbout) {
        UpdateDialog(
            version = version,
            onDismiss = {
                showAbout = false
                updateRevision++
            },
            onSkipped = onUpdateSkipped,
        )
    }
}

@Composable
private fun SettingsCard(content: @Composable () -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = Surface1),
        border = CardBorder,
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            content()
        }
    }
}
