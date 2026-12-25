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
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.runtime.setValue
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
        pendingChannelId = intent?.getStringExtra(WidgetUpdater.EXTRA_CHANNEL_ID)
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
        pendingChannelId = intent.getStringExtra(WidgetUpdater.EXTRA_CHANNEL_ID)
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
        !state.initialized -> Box(Modifier.fillMaxSize().background(Canvas))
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
    LaunchedEffect(initialChannelId) {
        if (initialChannelId != null) tab = 0
    }
    val navColors = NavigationBarItemDefaults.colors(
        selectedIconColor = Accent,
        selectedTextColor = Accent,
        unselectedIconColor = Tx3,
        unselectedTextColor = Tx3,
        indicatorColor = Accent.copy(alpha = 0.14f),
    )
    Scaffold(
        containerColor = Canvas,
        bottomBar = {
            NavigationBar(containerColor = Surface1, tonalElevation = 0.dp) {
                NavigationBarItem(
                    selected = tab == 0,
                    onClick = { tab = 0 },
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
                    icon = { Icon(NavIcons.Settings, contentDescription = "设置", modifier = Modifier.size(21.dp)) },
                    label = { Text("设置", fontSize = 11.sp) },
                )
            }
        },
    ) { padding ->
        when (tab) {
            0 -> DashboardScreen(
                state = state,
                viewModel = viewModel,
                initialChannelId = initialChannelId,
                onChannelConsumed = onChannelConsumed,
                modifier = Modifier.padding(padding),
            )
            1 -> RemoteScreen(state, viewModel, Modifier.padding(padding))
            else -> SettingsScreen(state, viewModel, Modifier.padding(padding), updateAvailable, onUpdateSkipped)
        }
    }
}
