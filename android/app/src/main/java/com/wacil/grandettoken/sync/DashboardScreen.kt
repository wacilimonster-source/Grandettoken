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
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.ChannelOrdering
import com.wacil.grandettoken.sync.sync.ChannelSort
import com.wacil.grandettoken.sync.sync.CheckinSnapshot
import kotlinx.coroutines.delay
import org.json.JSONArray

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DashboardScreen(
    state: SyncUiState,
    viewModel: SyncViewModel,
    initialChannelId: String?,
    onChannelConsumed: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val prefs = remember(context) { context.getSharedPreferences("grandettoken_display", Context.MODE_PRIVATE) }
    var sortName by rememberSaveable {
        mutableStateOf(prefs.getString("channelSort", ChannelSort.Urgency.name) ?: ChannelSort.Urgency.name)
    }
    var customOrder by remember { mutableStateOf(readChannelOrder(prefs.getString("channelOrder", null))) }
    var sortMenuOpen by remember { mutableStateOf(false) }
    var selectedId by rememberSaveable { mutableStateOf<String?>(null) }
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
    val visibleChannels = remember(channels, expiryOnly, expirySummary) {
        if (expiryOnly) channels.filter { it.platformId in expirySummary.channelIds } else channels
    }
    val sorted = remember(visibleChannels, sortMode, customOrder) {
        ChannelOrdering.sort(visibleChannels, sortMode, customOrder)
    }
    val listState = rememberLazyListState()
    val risky = if (sortMode == ChannelSort.Urgency && !expiryOnly) {
        sorted.filter(ChannelOrdering::needsAttention)
    } else {
        emptyList()
    }
    val rest = if (sortMode == ChannelSort.Urgency && !expiryOnly) {
        sorted.filterNot(ChannelOrdering::needsAttention)
    } else {
        sorted
    }
    val staleCount = merged?.staleChannels ?: 0

    LaunchedEffect(initialChannelId, merged) {
        val pending = initialChannelId ?: return@LaunchedEffect
        if (merged != null) {
            selectedId = pending
            onChannelConsumed()
        }
    }

    if (selectedId != null) {
        BackHandler { selectedId = null }
        val selected = channels.firstOrNull { it.platformId == selectedId }
        if (selected != null) {
            ChannelDetailScreen(
                ch = selected,
                now = now,
                modifier = modifier,
                loggedIn = state.loggedIn,
                backgroundMinutes = state.backgroundMinutes,
                onBack = { selectedId = null },
            )
        } else {
            Column(modifier.fillMaxSize().background(Canvas).padding(18.dp)) {
                TextButton(onClick = { selectedId = null }) { Text("‹ 返回面板", color = Accent) }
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
            isRefreshing = state.loading,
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
                if (state.loading) {
                    item {
                        LinearProgressIndicator(
                            modifier = Modifier.fillMaxWidth().height(2.dp),
                            color = Accent,
                            trackColor = Surface2,
                        )
                    }
                }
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
                        checkin = merged?.checkin,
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
                        if (expiryOnly) {
                            TextButton(
                                onClick = { expiryOnly = false },
                                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                            ) {
                                Text("显示全部", color = Accent, fontSize = 11.sp)
                            }
                        } else {
                            Text(sortMode.label, color = Tx4, fontSize = 11.sp)
                        }
                    }
                }
                if (sortMode == ChannelSort.Balance || sortMode == ChannelSort.DayUsage) {
                    item { Text("不同类型和币种分组排序;无数据排在组末。", color = Tx3, fontSize = 11.sp) }
                }
                if (sortMode == ChannelSort.Custom) {
                    item { Text("点击卡片右侧箭头调整顺序;排序只保存在这台手机。", color = Tx3, fontSize = 11.sp) }
                }
                if (risky.isNotEmpty()) {
                    item { SectionTitle("需要关注 · ${risky.size}") }
                    items(risky, key = { it.platformId }) { ch ->
                        ChannelCard(
                            ch = ch,
                            now = now,
                            customSort = false,
                            canMoveUp = false,
                            canMoveDown = false,
                            onDetail = { selectedId = ch.platformId },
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
                            customSort = sortMode == ChannelSort.Custom,
                            canMoveUp = index > 0,
                            canMoveDown = index >= 0 && index < sorted.lastIndex,
                            onDetail = { selectedId = ch.platformId },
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
    checkin: CheckinSnapshot?,
    channelCount: Int,
    onToggleExpiry: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        val expiryBorder = if (expiryOnly) BorderStroke(1.5.dp, Accent) else CardBorder
        Card(
            colors = CardDefaults.cardColors(containerColor = Surface1),
            border = expiryBorder,
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier
                .weight(1.35f)
                .clickable(enabled = expiry.hasConfirmed || expiryOnly, onClick = onToggleExpiry),
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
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
                Text(
                    text = when {
                        expiryOnly -> "${expiry.channelCount} 个渠道 · 点击取消筛选"
                        expiry.hasConfirmed -> "${expiry.channelCount} 个渠道 · 点击筛选"
                        channelCount > 0 -> "7 天内暂无到期"
                        else -> "等待数据"
                    },
                    color = if (expiryOnly) Accent else Tx3,
                    fontSize = 10.5.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Card(
            colors = CardDefaults.cardColors(containerColor = Surface1),
            border = CardBorder,
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.weight(0.95f),
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text("每日签到", color = Tx3, fontSize = 11.sp)
                val done = checkin?.done ?: 0
                val total = checkin?.total ?: 0
                val complete = total > 0 && done >= total
                Row(verticalAlignment = Alignment.Bottom) {
                    Text(
                        text = if (total > 0) "${if (complete) "✓ " else ""}$done" else "——",
                        color = if (complete) Ok else if (total > 0) Tx else Tx3,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                        style = TabularNumStyle,
                    )
                    if (total > 0) {
                        Text(
                            text = " /$total",
                            color = Tx3,
                            fontSize = 12.sp,
                            style = TabularNumStyle,
                            modifier = Modifier.padding(bottom = 2.dp),
                        )
                    }
                }
                if (total > 0) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(3.dp),
                        modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
                    ) {
                        val n = total.coerceAtMost(8)
                        for (i in 0 until n) {
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .height(3.dp)
                                    .clip(RoundedCornerShape(99.dp))
                                    .background(if (i < done) Ok else Surface3),
                            )
                        }
                    }
                } else {
                    Text("未启用", color = Tx3, fontSize = 10.5.sp)
                }
            }
        }
    }
}

private fun readChannelOrder(raw: String?): List<String> = runCatching {
    val array = JSONArray(raw ?: "[]")
    (0 until array.length()).mapNotNull { array.optString(it).takeIf(String::isNotBlank) }.distinct()
}.getOrDefault(emptyList())
