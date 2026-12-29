package com.wacil.grandettoken.sync

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.DeviceRemoteGroup
import com.wacil.grandettoken.sync.sync.RemoteEntryItem
import com.wacil.grandettoken.sync.sync.RemoteGrouping
import com.wacil.grandettoken.sync.sync.RemoteKindFilter
import com.wacil.grandettoken.sync.sync.RemoteLinkKind

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RemoteScreen(
    state: SyncUiState,
    viewModel: SyncViewModel,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val merged = state.merged
    val allLinks = merged?.remoteLinks.orEmpty()
    val failedSources = merged?.failedSources.orEmpty()

    var filterName by rememberSaveable { mutableStateOf(RemoteKindFilter.All.name) }
    val filter = RemoteKindFilter.entries.firstOrNull { it.name == filterName } ?: RemoteKindFilter.All
    var collapsedKeys by rememberSaveable { mutableStateOf(emptySet<String>()) }
    var topMenuOpen by remember { mutableStateOf(false) }
    var renamingGroup by remember { mutableStateOf<DeviceRemoteGroup?>(null) }
    var detailEntry by remember { mutableStateOf<Pair<DeviceRemoteGroup, RemoteEntryItem>?>(null) }

    val allGroups = remember(
        allLinks,
        state.remoteDeviceAliases,
        state.pinnedRemoteDevices,
        state.openedRemoteHashes,
        failedSources,
    ) {
        RemoteGrouping.groupDevices(
            links = allLinks,
            filter = RemoteKindFilter.All,
            aliases = state.remoteDeviceAliases,
            pinnedKeys = state.pinnedRemoteDevices,
            openedHashes = state.openedRemoteHashes,
            failedSources = failedSources,
        )
    }
    val visibleGroups = remember(
        allLinks,
        filter,
        state.remoteDeviceAliases,
        state.pinnedRemoteDevices,
        state.openedRemoteHashes,
        failedSources,
    ) {
        if (filter == RemoteKindFilter.All) {
            allGroups
        } else {
            RemoteGrouping.groupDevices(
                links = allLinks,
                filter = filter,
                aliases = state.remoteDeviceAliases,
                pinnedKeys = state.pinnedRemoteDevices,
                openedHashes = state.openedRemoteHashes,
                failedSources = failedSources,
            )
        }
    }

    val zcodeCount = remember(allLinks) { allLinks.count { it.kind == RemoteLinkKind.Zcode } }
    val agCount = remember(allLinks) { allLinks.count { it.kind == RemoteLinkKind.Antigravity } }
    val showFilterBar = (zcodeCount > 0 && agCount > 0) || filter != RemoteKindFilter.All
    val totalUsable = remember(allGroups) { allGroups.sumOf { it.usableCount } }

    LaunchedEffect(Unit) {
        val now = System.currentTimeMillis() / 1000
        if (!state.loading && now - state.lastRefresh >= 10) {
            viewModel.refresh(manual = false)
        }
    }

    Column(modifier = modifier.fillMaxSize().background(Canvas)) {
        TopAppBar(
            title = {
                Column {
                    Text("远程控制", color = Tx, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                    val sub = when {
                        state.loading -> "正在同步…"
                        allGroups.isNotEmpty() -> buildString {
                            append("${allGroups.size} 台设备 · $totalUsable 项可用")
                            if (state.lastRefresh > 0L) {
                                append(" · ${formatShortClock(state.lastRefresh)}")
                            }
                        }
                        else -> ""
                    }
                    if (sub.isNotEmpty()) {
                        Text(
                            sub,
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
                    TextButton(
                        onClick = { topMenuOpen = true },
                        contentPadding = PaddingValues(horizontal = 8.dp),
                    ) {
                        Text("⋮", color = Tx2, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    }
                    DropdownMenu(
                        expanded = topMenuOpen,
                        onDismissRequest = { topMenuOpen = false },
                        containerColor = Surface2,
                    ) {
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = (if (!state.remotePreferChooser) "✓ " else "   ") + "点击打开：默认浏览器",
                                    color = Tx,
                                    fontSize = 13.sp,
                                )
                            },
                            onClick = {
                                viewModel.setRemotePreferChooser(false)
                                topMenuOpen = false
                            },
                        )
                        DropdownMenuItem(
                            text = {
                                Text(
                                    text = (if (state.remotePreferChooser) "✓ " else "   ") + "点击打开：每次选择浏览器",
                                    color = Tx,
                                    fontSize = 13.sp,
                                )
                            },
                            onClick = {
                                viewModel.setRemotePreferChooser(true)
                                topMenuOpen = false
                            },
                        )
                    }
                }
            },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = Surface1),
        )
        state.error?.let { err ->
            RemoteNoticeBanner(text = err, tone = Bad)
        }
        if (failedSources.isNotEmpty() && allLinks.isNotEmpty()) {
            RemoteNoticeBanner(
                text = "部分设备上次同步失败，已保留旧快照并禁用过期入口",
                tone = Warn,
            )
        }

        if (showFilterBar) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Surface1)
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 14.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RemoteFilterChip(
                    label = "全部 ${allLinks.size}",
                    selected = filter == RemoteKindFilter.All,
                    onClick = { filterName = RemoteKindFilter.All.name },
                )
                if (zcodeCount > 0 || filter == RemoteKindFilter.Zcode) {
                    RemoteFilterChip(
                        label = "ZCode $zcodeCount",
                        selected = filter == RemoteKindFilter.Zcode,
                        onClick = { filterName = RemoteKindFilter.Zcode.name },
                    )
                }
                if (agCount > 0 || filter == RemoteKindFilter.Antigravity) {
                    RemoteFilterChip(
                        label = "Antigravity $agCount",
                        selected = filter == RemoteKindFilter.Antigravity,
                        onClick = { filterName = RemoteKindFilter.Antigravity.name },
                    )
                }
            }
        }

        PullToRefreshBox(
            isRefreshing = state.manualRefreshing,
            onRefresh = { viewModel.refresh(manual = true) },
            modifier = Modifier.fillMaxSize(),
        ) {
            when {
                allLinks.isEmpty() -> {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState())
                            .padding(24.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("暂无远程访问链接", color = Tx, fontWeight = FontWeight.Medium, fontSize = 15.sp)
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = "请在电脑端「设置 → 同步到手机」开启『同步远程访问链接』，并确认 ZCode 或 Antigravity 已开启远程控制。",
                                color = Tx3,
                                fontSize = 12.sp,
                                lineHeight = 18.sp,
                            )
                            Spacer(Modifier.height(14.dp))
                            OutlinedButton(onClick = { viewModel.refresh(manual = true) }) {
                                Text("立即拉取", color = Accent)
                            }
                        }
                    }
                }
                visibleGroups.isEmpty() -> {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState())
                            .padding(24.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("当前筛选下无远程入口", color = Tx, fontWeight = FontWeight.Medium, fontSize = 15.sp)
                            Spacer(Modifier.height(8.dp))
                            Text("可切换其他工具筛选或查看全部设备。", color = Tx3, fontSize = 12.sp)
                            Spacer(Modifier.height(14.dp))
                            OutlinedButton(onClick = { filterName = RemoteKindFilter.All.name }) {
                                Text("查看全部", color = Accent)
                            }
                        }
                    }
                }
                else -> {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        items(visibleGroups, key = { it.groupKey }) { group ->
                            val collapsed = group.groupKey in collapsedKeys
                            DeviceGroupCard(
                                group = group,
                                collapsed = collapsed,
                                preferChooser = state.remotePreferChooser,
                                onToggleCollapse = {
                                    collapsedKeys = if (collapsed) {
                                        collapsedKeys - group.groupKey
                                    } else {
                                        collapsedKeys + group.groupKey
                                    }
                                },
                                onRename = { renamingGroup = group },
                                onTogglePin = { viewModel.toggleRemoteDevicePinned(group.groupKey) },
                                onOpenEntry = { entry, useChooser ->
                                    if (openRemoteInBrowser(context, entry.link, chooser = useChooser)) {
                                        viewModel.markRemoteOpened(entry.link.stableKey, entry.urlHash)
                                    }
                                },
                                onCopyEntry = { entry -> copyRemoteLink(context, entry.link.url) },
                                onShowDetail = { entry -> detailEntry = group to entry },
                            )
                        }
                    }
                }
            }
        }
    }

    renamingGroup?.let { group ->
        RenameDeviceDialog(
            group = group,
            onDismiss = { renamingGroup = null },
            onSave = { newAlias ->
                viewModel.setRemoteDeviceAlias(group.groupKey, newAlias)
                renamingGroup = null
            },
        )
    }

    detailEntry?.let { (group, entry) ->
        RemoteDetailDialog(
            group = group,
            entry = entry,
            onOpen = {
                if (openRemoteInBrowser(context, entry.link, chooser = state.remotePreferChooser)) {
                    viewModel.markRemoteOpened(entry.link.stableKey, entry.urlHash)
                    detailEntry = null
                }
            },
            onCopy = { copyRemoteLink(context, entry.link.url) },
            onDismiss = { detailEntry = null },
        )
    }
}

@Composable
private fun RemoteNoticeBanner(text: String, tone: Color) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .background(tone.copy(alpha = 0.12f))
            .padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Text(text = text, color = tone, fontSize = 12.sp, lineHeight = 16.sp)
    }
}

@Composable
private fun RemoteFilterChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        label = {
            Text(
                text = label,
                fontSize = 12.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            )
        },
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
