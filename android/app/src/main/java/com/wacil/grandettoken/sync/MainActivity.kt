package com.wacil.grandettoken.sync

import android.content.Context
import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.wacil.grandettoken.sync.update.AndroidUpdateRepository
import com.wacil.grandettoken.sync.update.UpdateCheckResult
import com.wacil.grandettoken.sync.widget.WidgetUpdater
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private var pendingChannelId by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        pendingChannelId = consumeChannelExtra(intent)
        // 上次把 APK 交给系统安装器后，只有真的装上新版才清理旧包与跳过记录。
        AndroidUpdateRepository.confirmInstalled(this)
        NotificationHelper.ensureChannel(this)
        setContent {
            GrandettokenTheme {
                SyncApp(
                    initialChannelId = pendingChannelId,
                    onChannelConsumed = { pendingChannelId = null },
                )
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        pendingChannelId = consumeChannelExtra(intent)
    }

    /** 一次性消费渠道深链 extra 并从 Intent 移除，防止配置重建（旋屏/主题变更）重复打开旧详情。 */
    private fun consumeChannelExtra(source: Intent?): String? {
        val channelId = source?.getStringExtra(WidgetUpdater.EXTRA_CHANNEL_ID)
        if (channelId != null) {
            source.removeExtra(WidgetUpdater.EXTRA_CHANNEL_ID)
        }
        return channelId
    }
}

@Composable
private fun SyncApp(
    viewModel: SyncViewModel = viewModel(),
    initialChannelId: String? = null,
    onChannelConsumed: () -> Unit = {},
) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val lifecycleOwner = LocalLifecycleOwner.current
    val context = LocalContext.current.applicationContext
    val updateAvailable = remember { mutableStateOf(false) }
    val updateScope = rememberCoroutineScope()
    val updatePrefs = remember(context) {
        context.getSharedPreferences("grandettoken_update", Context.MODE_PRIVATE)
    }
    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_START -> {
                    viewModel.startPolling()
                    // 回前台立刻刷一次,不要等轮询首轮(60s/300s)才更新;非 force,刚刷过时只是一次 304。
                    viewModel.refresh()
                    updateScope.launch {
                        if (!updatePrefs.getBoolean("autoCheck", true)) return@launch
                        val now = System.currentTimeMillis()
                        val lastAttempt = updatePrefs.getLong("lastAutoAttempt", 0L)
                        val gap = if (updatePrefs.getLong("lastSuccessfulCheck", 0L) >= lastAttempt) {
                            24L * 60L * 60L * 1000L
                        } else {
                            60L * 60L * 1000L
                        }
                        if (now - lastAttempt < gap) return@launch
                        updatePrefs.edit().putLong("lastAutoAttempt", now).apply()
                        val result = runCatching {
                            withContext(Dispatchers.IO) { AndroidUpdateRepository.check(context) }
                        }.getOrNull()
                        if (result != null) updatePrefs.edit().putLong("lastSuccessfulCheck", now).apply()
                        if (result is UpdateCheckResult.Available) {
                            updateAvailable.value =
                                updatePrefs.getLong("skippedVersionCode", -1L) != result.payload.versionCode
                        } else if (result == UpdateCheckResult.UpToDate) {
                            updateAvailable.value = false
                        }
                    }
                }
                Lifecycle.Event.ON_STOP -> viewModel.stopPolling()
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            viewModel.stopPolling()
        }
    }

    when {
        !state.initialized -> Box(
            modifier = Modifier.fillMaxSize().background(Canvas),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                CircularProgressIndicator(
                    color = Accent,
                    strokeWidth = 2.5.dp,
                    modifier = Modifier.size(28.dp),
                )
                Text("正在加载…", color = Tx3, fontSize = 12.sp)
            }
        }
        state.group == null -> PairScreen(state, viewModel::join, updateAvailable.value) {
            updateAvailable.value = false
        }
        else -> MainScaffold(
            state = state,
            viewModel = viewModel,
            updateAvailable = updateAvailable.value,
            initialChannelId = initialChannelId,
            onChannelConsumed = onChannelConsumed,
            onUpdateSkipped = { updateAvailable.value = false },
        )
    }
}

@Composable
private fun MainScaffold(
    state: SyncUiState,
    viewModel: SyncViewModel,
    updateAvailable: Boolean,
    initialChannelId: String?,
    onChannelConsumed: () -> Unit,
    onUpdateSkipped: () -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var selectedChannelId by rememberSaveable { mutableStateOf<String?>(null) }
    val stateHolder = rememberSaveableStateHolder()
    LaunchedEffect(initialChannelId, state.merged) {
        val pending = initialChannelId ?: return@LaunchedEffect
        tab = 0
        if (state.merged != null) {
            selectedChannelId = pending
            onChannelConsumed()
        }
    }
    val navColors = NavigationBarItemDefaults.colors(
        selectedIconColor = Accent,
        selectedTextColor = Accent,
        unselectedIconColor = Tx3,
        unselectedTextColor = Tx3,
        indicatorColor = Accent.copy(alpha = 0.14f),
    )
    val inDetail = tab == 0 && selectedChannelId != null
    Scaffold(
        containerColor = Canvas,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        bottomBar = {
            if (!inDetail) {
                NavigationBar(containerColor = Surface1, tonalElevation = 0.dp) {
                    NavigationBarItem(
                        selected = tab == 0,
                        onClick = {
                            tab = 0
                            selectedChannelId = null
                        },
                        colors = navColors,
                        icon = { Icon(NavIcons.Panel, contentDescription = "面板", modifier = Modifier.size(21.dp)) },
                        label = { Text("面板", fontSize = 11.sp) },
                    )
                    NavigationBarItem(
                        selected = tab == 1,
                        onClick = { tab = 1 },
                        colors = navColors,
                        icon = { Icon(NavIcons.Remote, contentDescription = "远程", modifier = Modifier.size(21.dp)) },
                        label = { Text("远程", fontSize = 11.sp) },
                    )
                    NavigationBarItem(
                        selected = tab == 2,
                        onClick = { tab = 2 },
                        colors = navColors,
                        icon = {
                            BadgedBox(
                                badge = {
                                    if (updateAvailable) {
                                        Badge(containerColor = Accent)
                                    }
                                },
                            ) {
                                Icon(NavIcons.Settings, contentDescription = "设置", modifier = Modifier.size(21.dp))
                            }
                        },
                        label = { Text("设置", fontSize = 11.sp) },
                    )
                }
            }
        },
    ) { padding ->
        val contentMod = Modifier.padding(padding).consumeWindowInsets(padding)
        stateHolder.SaveableStateProvider(key = tab) {
            when (tab) {
                0 -> DashboardScreen(
                    state = state,
                    viewModel = viewModel,
                    selectedId = selectedChannelId,
                    onSelectChannel = { selectedChannelId = it },
                    modifier = contentMod,
                )
                1 -> RemoteScreen(state, viewModel, contentMod)
                else -> SettingsScreen(state, viewModel, contentMod, updateAvailable, onUpdateSkipped)
            }
        }
    }
}
