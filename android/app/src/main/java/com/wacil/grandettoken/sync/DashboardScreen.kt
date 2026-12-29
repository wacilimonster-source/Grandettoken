package com.wacil.grandettoken.sync

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.ChannelOrdering
import com.wacil.grandettoken.sync.sync.ChannelSort
import kotlinx.coroutines.delay
import org.json.JSONArray

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DashboardScreen(
    state: SyncUiState,
    viewModel: SyncViewModel,
    selectedId: String?,
    onSelectChannel: (String?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val prefs = remember(context) { context.getSharedPreferences("grandettoken_display", Context.MODE_PRIVATE) }
    var sortName by rememberSaveable {
        mutableStateOf(prefs.getString("channelSort", ChannelSort.Urgency.name) ?: ChannelSort.Urgency.name)
    }
    var customOrder by remember { mutableStateOf(readChannelOrder(prefs.getString("channelOrder", null))) }
    var sortMenuOpen by remember { mutableStateOf(false) }
    var reordering by rememberSaveable { mutableStateOf(false) }
    var expiryOnly by rememberSaveable { mutableStateOf(false) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis() / 1000L) }

    LaunchedEffect(Unit) {
        while (true) {
            delay(30_000L)
            now = System.currentTimeMillis() / 1000L
        }
    }

    val merged = state.merged
    val channels = merged?.channels.orEmpty()
    val expirySummary = remember(channels, now) { SemanticDate.expirySummary(channels, now) }
    LaunchedEffect(expirySummary.hasConfirmed) {
        if (!expirySummary.hasConfirmed && expiryOnly) expiryOnly = false
    }

    val sortMode = ChannelSort.entries.firstOrNull { it.name == sortName } ?: ChannelSort.Urgency
    LaunchedEffect(sortMode, expiryOnly) {
        if (sortMode != ChannelSort.Custom || expiryOnly) reordering = false
    }
    val visibleChannels = remember(channels, expiryOnly, expirySummary) {
        if (expiryOnly) channels.filter { it.platformId in expirySummary.channelIds } else channels
    }
    val sorted = remember(visibleChannels, sortMode, customOrder) {
        ChannelOrdering.sort(visibleChannels, sortMode, customOrder)
    }
    val listState = rememberLazyListState()
    val risky = if (sortMode == ChannelSort.Urgency && !expiryOnly) {
        sorted.filter { ChannelOrdering.needsAttention(it, now) }
    } else {
        emptyList()
    }
    val rest = if (sortMode == ChannelSort.Urgency && !expiryOnly) {
        sorted.filterNot { ChannelOrdering.needsAttention(it, now) }
    } else {
        sorted
    }
    val staleCount = merged?.staleChannels ?: 0
    val canReorder = sortMode == ChannelSort.Custom && !expiryOnly && sorted.size > 1

    if (selectedId != null) {
        BackHandler { onSelectChannel(null) }
        val selected = channels.firstOrNull { it.platformId == selectedId }
        if (selected != null) {
            ChannelDetailScreen(
                ch = selected,
                now = now,
                modifier = modifier,
                loggedIn = state.loggedIn,
                backgroundMinutes = state.backgroundMinutes,
                refreshing = state.manualRefreshing,
                onRefresh = { viewModel.refresh(manual = true) },
                onBack = { onSelectChannel(null) },
            )
        } else {
            Column(modifier.fillMaxSize().background(Canvas).padding(18.dp)) {
                TextButton(onClick = { onSelectChannel(null) }) { Text("‹ 返回面板", color = Accent) }
                Banner("渠道暂不可用", "刷新后该渠道已不在同步组中。", Warn)
            }
        }
        return
    }

    fun moveChannel(id: String, delta: Int) {
        val ids = sorted.map { it.platformId }.toMutableList()
        val from = ids.indexOf(id)
        val to = from + delta
        if (from < 0 || to !in ids.indices) return
        java.util.Collections.swap(ids, from, to)
        customOrder = ids + customOrder.filterNot { it in ids }
        prefs.edit().putString("channelOrder", JSONArray(customOrder).toString()).apply()
    }

    val subtitle = when {
        state.loading -> "正在同步…"
        state.lastRefresh > 0L -> "上次同步 ${relativeTime(state.lastRefresh, now)}"
        else -> "下拉刷新获取最新数据"
    }

    Scaffold(
        modifier = modifier,
        containerColor = Canvas,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            TopAppBar(
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(
                            modifier = Modifier
                                .size(26.dp)
                                .clip(RoundedCornerShape(7.dp))
                                .background(Accent.copy(alpha = 0.16f)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text("G", color = Accent, fontSize = 13.sp, fontWeight = FontWeight.Bold)
                        }
                        Spacer(Modifier.width(9.dp))
                        Column {
                            Text("Grandettoken", color = Tx, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                            Text(
                                subtitle,
                                color = if (state.loading) Accent else Tx3,
                                fontSize = 11.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                },
                actions = {
                    if (canReorder) {
                        TextButton(
                            onClick = { reordering = !reordering },
                            contentPadding = PaddingValues(horizontal = 8.dp),
                        ) {
                            Text(
                                text = if (reordering) "完成" else "调整顺序",
                                color = if (reordering) Accent else Tx2,
                                fontSize = 12.5.sp,
                                fontWeight = if (reordering) FontWeight.SemiBold else FontWeight.Medium,
                            )
                        }
                    }
                    Box {
                        IconButton(onClick = { sortMenuOpen = true }) {
                            Icon(
                                imageVector = NavIcons.Sort,
                                contentDescription = "排序方式",
                                tint = Tx2,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        DropdownMenu(
                            expanded = sortMenuOpen,
                            onDismissRequest = { sortMenuOpen = false },
                            containerColor = Surface2,
                        ) {
                            ChannelSort.entries.forEach { option ->
                                DropdownMenuItem(
                                    text = {
                                        Text(
                                            text = (if (option == sortMode) "✓ " else "   ") + option.label,
                                            color = if (option == sortMode) Accent else Tx,
                                            fontSize = 13.sp,
                                        )
                                    },
                                    onClick = {
                                        if (option == ChannelSort.Custom && customOrder.isEmpty()) {
                                            customOrder = sorted.map { it.platformId }
                                            prefs.edit().putString("channelOrder", JSONArray(customOrder).toString()).apply()
                                        }
                                        sortName = option.name
                                        prefs.edit().putString("channelSort", option.name).apply()
                                        sortMenuOpen = false
                                    },
                                )
                            }
                        }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Surface1,
                    titleContentColor = Tx,
                ),
            )
        },
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = state.manualRefreshing,
            onRefresh = { viewModel.refresh(manual = true) },
            modifier = Modifier
                .padding(padding)
                .fillMaxSize(),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                state = listState,
                contentPadding = PaddingValues(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                state.error?.let {
                    item { Banner("同步失败", it, Bad) }
                }
                if (staleCount > 0) {
                    item {
                        Banner(
                            "$staleCount 个渠道数据较旧",
                            "数字仍是最后一次成功取数的结果。",
                            Warn,
                        )
                    }
                }
                item {
                    SummaryBand(
                        expiry = expirySummary,
                        expiryOnly = expiryOnly,
                        channelCount = channels.size,
                        onToggleExpiry = {
                            if (expirySummary.hasConfirmed || expiryOnly) {
                                expiryOnly = !expiryOnly
                            }
                        },
                    )
                }
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val heading = if (expiryOnly) {
                            "7 日临期 · ${sorted.size}/${channels.size}"
                        } else {
                            "渠道 · ${channels.size}"
                        }
                        SectionTitle(heading)
                        Spacer(Modifier.weight(1f))
                        Text(
                            text = if (expiryOnly) "已筛选临期" else sortMode.label,
                            color = if (expiryOnly) Accent else Tx4,
                            fontSize = 11.sp,
                        )
                    }
                }
                if (sortMode == ChannelSort.Balance || sortMode == ChannelSort.DayUsage) {
                    item { Text("不同类型和币种分组排序;无数据排在组末。", color = Tx3, fontSize = 11.sp) }
                }
                if (sortMode == ChannelSort.Custom && !expiryOnly) {
                    item {
                        Text(
                            if (reordering) "使用右侧箭头调整顺序，完成后点右上角「完成」；排序仅保存在本机。"
                            else "点右上角「调整顺序」排序渠道；排序只保存在这台手机。",
                            color = Tx3,
                            fontSize = 11.sp,
                        )
                    }
                }
                if (risky.isNotEmpty()) {
                    item { SectionTitle("需要关注 · ${risky.size}") }
                    items(risky, key = { it.platformId }) { ch ->
                        ChannelCard(
                            ch = ch,
                            now = now,
                            reordering = false,
                            canMoveUp = false,
                            canMoveDown = false,
                            onDetail = { onSelectChannel(ch.platformId) },
                            onMove = {},
                        )
                    }
                }
                if (rest.isNotEmpty()) {
                    if (risky.isNotEmpty()) item { SectionTitle("其他渠道 · ${rest.size}") }
                    items(rest, key = { it.platformId }) { ch ->
                        val index = sorted.indexOfFirst { it.platformId == ch.platformId }
                        ChannelCard(
                            ch = ch,
                            now = now,
                            reordering = reordering && canReorder,
                            canMoveUp = index > 0,
                            canMoveDown = index >= 0 && index < sorted.lastIndex,
                            onDetail = { onSelectChannel(ch.platformId) },
                            onMove = { moveChannel(ch.platformId, it) },
                        )
                    }
                }
                if (channels.isEmpty() && !state.loading) {
                    item {
                        Card(
                            colors = CardDefaults.cardColors(containerColor = Surface1),
                            border = CardBorder,
                            shape = RoundedCornerShape(12.dp),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                "同步组还没有可展示的渠道。等电脑端发布一次,或检查同步码是否来自另一个组。",
                                color = Tx2,
                                fontSize = 12.sp,
                                lineHeight = 18.sp,
                                modifier = Modifier.padding(16.dp),
                            )
                        }
                    }
                }
                item { Spacer(Modifier.height(8.dp)) }
            }
        }
    }
}

@Composable
private fun SummaryBand(
    expiry: ExpirySummary,
    expiryOnly: Boolean,
    channelCount: Int,
    onToggleExpiry: () -> Unit,
) {
    val interactive = expiry.hasConfirmed || expiryOnly
    val expiryBorder = if (expiryOnly) BorderStroke(1.5.dp, Accent) else CardBorder
    Card(
        colors = CardDefaults.cardColors(containerColor = Surface1),
        border = expiryBorder,
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(
                    enabled = interactive,
                    role = Role.Button,
                    onClickLabel = if (expiryOnly) "取消筛选临期渠道" else "筛选临期渠道",
                    onClick = onToggleExpiry,
                )
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    "7 日临期积分",
                    color = if (expiryOnly) Accent else Tx3,
                    fontSize = 11.sp,
                )
                Text(
                    text = when {
                        expiry.hasConfirmed -> expiry.formattedTotal()
                        channelCount > 0 -> "暂无"
                        else -> "——"
                    },
                    color = when {
                        expiryOnly -> Accent
                        expiry.hasConfirmed -> Tx
                        else -> Tx3
                    },
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Bold,
                    style = TabularNumStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(12.dp))
            if (interactive) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(99.dp))
                        .background(if (expiryOnly) Accent.copy(alpha = 0.16f) else Surface2)
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                ) {
                    Text(
                        text = if (expiryOnly) {
                            "${expiry.channelCount} 个渠道 · 取消筛选"
                        } else {
                            "${expiry.channelCount} 个渠道 · 筛选"
                        },
                        color = if (expiryOnly) Accent else Tx2,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                    )
                }
            } else {
                Text(
                    text = if (channelCount > 0) "7 天内暂无到期" else "等待数据",
                    color = Tx3,
                    fontSize = 11.sp,
                    maxLines = 1,
                )
            }
        }
    }
}

private fun readChannelOrder(raw: String?): List<String> = runCatching {
    val array = JSONArray(raw ?: "[]")
    (0 until array.length()).mapNotNull { array.optString(it).takeIf(String::isNotBlank) }.distinct()
}.getOrDefault(emptyList())
