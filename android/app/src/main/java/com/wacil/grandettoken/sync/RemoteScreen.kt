package com.wacil.grandettoken.sync

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.DeviceRemoteGroup
import com.wacil.grandettoken.sync.sync.DeviceRemoteStatus
import com.wacil.grandettoken.sync.sync.RemoteEntryItem
import com.wacil.grandettoken.sync.sync.RemoteGrouping
import com.wacil.grandettoken.sync.sync.RemoteKindFilter
import com.wacil.grandettoken.sync.sync.RemoteLinkKind
import com.wacil.grandettoken.sync.sync.RemoteLinkSnapshot
import com.wacil.grandettoken.sync.sync.SyncMerge
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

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

    // 进入远程页时若距上次同步超过 10 秒，自动发起一次带 ETag 的轻量刷新，拿到最新链接。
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
                    Text("远程控制", color = Tx, fontWeight = FontWeight.SemiBold, fontSize = 18.sp)
                    if (allGroups.isNotEmpty()) {
                        val sub = buildString {
                            append("${allGroups.size} 台设备 · $totalUsable 项可用")
                            if (state.lastRefresh > 0L) {
                                append(" · ${formatShortClock(state.lastRefresh)}")
                            }
                        }
                        Text(sub, color = Tx3, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            },
            actions = {
                TextButton(
                    onClick = { viewModel.refresh(manual = true) },
                    enabled = !state.loading,
                ) {
                    Text(if (state.loading) "同步中…" else "刷新", color = Accent, fontSize = 13.sp)
                }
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
        if (state.loading) {
            LinearProgressIndicator(
                modifier = Modifier.fillMaxWidth().height(2.dp),
                color = Accent,
                trackColor = Surface2,
            )
        }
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
            isRefreshing = state.loading,
            onRefresh = { viewModel.refresh(manual = true) },
            modifier = Modifier.fillMaxSize(),
        ) {
            when {
                allLinks.isEmpty() -> {
                    Box(
                        modifier = Modifier.fillMaxSize().padding(24.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("暂无远程访问链接", color = Tx, fontWeight = FontWeight.Medium, fontSize = 15.sp)
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = "请在电脑端「设置 → 手机同步」开启『同步远程访问链接』，并确认 ZCode 或 Antigravity 已开启远程控制。",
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
                        modifier = Modifier.fillMaxSize().padding(24.dp),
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
            selectedContainerColor = Accent.copy(alpha = 0.20f),
            selectedLabelColor = Accent,
        ),
        border = FilterChipDefaults.filterChipBorder(
            enabled = true,
            selected = selected,
            borderColor = Line,
            selectedBorderColor = Accent.copy(alpha = 0.55f),
        ),
    )
}

@Composable
private fun DeviceGroupCard(
    group: DeviceRemoteGroup,
    collapsed: Boolean,
    preferChooser: Boolean,
    onToggleCollapse: () -> Unit,
    onRename: () -> Unit,
    onTogglePin: () -> Unit,
    onOpenEntry: (RemoteEntryItem, Boolean) -> Unit,
    onCopyEntry: (RemoteEntryItem) -> Unit,
    onShowDetail: (RemoteEntryItem) -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }

    val statusColor = when (group.status) {
        DeviceRemoteStatus.Available, DeviceRemoteStatus.Partial -> Ok
        DeviceRemoteStatus.Stale -> Warn
        DeviceRemoteStatus.Disabled -> Tx3
    }
    val statusSummary = when (group.status) {
        DeviceRemoteStatus.Available -> "${group.usableCount} 项可用"
        DeviceRemoteStatus.Partial -> "${group.usableCount}/${group.totalCount} 项可用"
        DeviceRemoteStatus.Stale -> "上次拉取失败 · 旧快照"
        DeviceRemoteStatus.Disabled -> "远程未开启"
    }
    val subtitleText = buildString {
        append(statusSummary)
        if (group.subtitleHost.isNotBlank()) {
            append(" · ")
            append(group.subtitleHost)
        }
    }
    val borderColor = if (group.status == DeviceRemoteStatus.Stale) Warn.copy(alpha = 0.55f) else Line

    Card(
        shape = RoundedCornerShape(14.dp),
        colors = CardDefaults.cardColors(containerColor = Surface2),
        border = BorderStroke(1.dp, borderColor),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onToggleCollapse)
                    .padding(start = 14.dp, end = 6.dp, top = 12.dp, bottom = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(8.dp)
                        .clip(CircleShape)
                        .background(statusColor),
                )
                Spacer(Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = group.displayTitle,
                            color = Tx,
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 15.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (group.pinned) {
                            RemoteBadge(text = "置顶", color = Accent)
                        }
                        if (collapsed && group.hasUpdatedLink) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(Accent),
                            )
                        }
                    }
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = subtitleText,
                        color = if (group.status == DeviceRemoteStatus.Stale) Warn else Tx3,
                        fontSize = 11.5.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = if (collapsed) "▸" else "▾",
                    color = Tx3,
                    fontSize = 13.sp,
                    modifier = Modifier.padding(horizontal = 6.dp),
                )
                Box {
                    Box(
                        modifier = Modifier
                            .size(34.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .clickable { menuOpen = true },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("⋯", color = Tx2, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                    }
                    DropdownMenu(
                        expanded = menuOpen,
                        onDismissRequest = { menuOpen = false },
                        containerColor = Surface3,
                    ) {
                        DropdownMenuItem(
                            text = { Text("设置设备备注名", color = Tx, fontSize = 13.sp) },
                            onClick = {
                                menuOpen = false
                                onRename()
                            },
                        )
                        DropdownMenuItem(
                            text = {
                                Text(
                                    if (group.pinned) "取消置顶" else "置顶该设备",
                                    color = Tx,
                                    fontSize = 13.sp,
                                )
                            },
                            onClick = {
                                menuOpen = false
                                onTogglePin()
                            },
                        )
                        DropdownMenuItem(
                            text = {
                                Text(
                                    if (collapsed) "展开入口" else "折叠入口",
                                    color = Tx2,
                                    fontSize = 13.sp,
                                )
                            },
                            onClick = {
                                menuOpen = false
                                onToggleCollapse()
                            },
                        )
                    }
                }
            }

            if (!collapsed) {
                group.entries.forEach { entry ->
                    HorizontalDivider(color = Line, thickness = 1.dp)
                    RemoteEntryRow(
                        entry = entry,
                        preferChooser = preferChooser,
                        onPrimaryOpen = { onOpenEntry(entry, preferChooser) },
                        onAlternateOpen = { onOpenEntry(entry, !preferChooser) },
                        onCopy = { onCopyEntry(entry) },
                        onShowDetail = { onShowDetail(entry) },
                    )
                }
            }
        }
    }
}

@Composable
private fun RemoteEntryRow(
    entry: RemoteEntryItem,
    preferChooser: Boolean,
    onPrimaryOpen: () -> Unit,
    onAlternateOpen: () -> Unit,
    onCopy: () -> Unit,
    onShowDetail: () -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val link = entry.link
    val canUse = entry.canUse

    val (kindShort, kindName, kindAccent) = when (link.kind) {
        RemoteLinkKind.Zcode -> Triple("ZC", "ZCode", Accent)
        RemoteLinkKind.Antigravity -> Triple("AG", "Antigravity", Ok)
        RemoteLinkKind.Unknown -> Triple("?", "未知", Tx3)
    }

    val secondaryLine = when {
        link.stale -> "上次拉取失败，已禁用打开以防连接过期会话"
        !link.enabled -> "电脑端远程控制开关未开启"
        else -> buildString {
            append(link.accountHint.ifBlank { entry.summary })
            append(" · ")
            append(formatRemoteTime(link.updatedAt))
        }
    }
    val secondaryColor = when {
        link.stale -> Warn
        !link.enabled -> Tx3
        else -> Tx2
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 14.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(34.dp)
                .clip(RoundedCornerShape(9.dp))
                .background(kindAccent.copy(alpha = if (canUse) 0.16f else 0.08f)),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = kindShort,
                color = if (canUse) kindAccent else Tx3,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
            )
        }
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = link.label.ifBlank { kindName },
                    color = if (canUse) Tx else Tx2,
                    fontWeight = FontWeight.Medium,
                    fontSize = 14.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (entry.updated) {
                    RemoteBadge(text = "已更新", color = Accent)
                }
                if (link.stale) {
                    RemoteBadge(text = "旧快照", color = Warn)
                } else if (!link.enabled) {
                    RemoteBadge(text = "未开启", color = Tx3)
                }
            }
            Spacer(Modifier.height(2.dp))
            Text(
                text = secondaryLine,
                color = secondaryColor,
                fontSize = 11.5.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(8.dp))
        Button(
            onClick = onPrimaryOpen,
            enabled = canUse,
            shape = RoundedCornerShape(9.dp),
            colors = ButtonDefaults.buttonColors(
                containerColor = Accent,
                contentColor = Color(0xFF0B1020),
                disabledContainerColor = Surface3,
                disabledContentColor = Tx3,
            ),
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
            modifier = Modifier.height(32.dp),
        ) {
            Text("打开", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        }
        Spacer(Modifier.width(2.dp))
        Box {
            Box(
                modifier = Modifier
                    .size(32.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable { menuOpen = true },
                contentAlignment = Alignment.Center,
            ) {
                Text("⋯", color = Tx2, fontSize = 15.sp, fontWeight = FontWeight.Bold)
            }
            DropdownMenu(
                expanded = menuOpen,
                onDismissRequest = { menuOpen = false },
                containerColor = Surface3,
            ) {
                DropdownMenuItem(
                    text = {
                        Text(
                            text = if (preferChooser) "用默认浏览器打开" else "选择浏览器打开",
                            color = if (canUse) Tx else Tx3,
                            fontSize = 13.sp,
                        )
                    },
                    enabled = canUse,
                    onClick = {
                        menuOpen = false
                        onAlternateOpen()
                    },
                )
                DropdownMenuItem(
                    text = {
                        Text(
                            text = "复制链接",
                            color = if (canUse) Tx else Tx3,
                            fontSize = 13.sp,
                        )
                    },
                    enabled = canUse,
                    onClick = {
                        menuOpen = false
                        onCopy()
                    },
                )
                DropdownMenuItem(
                    text = { Text("连接详情", color = Tx2, fontSize = 13.sp) },
                    onClick = {
                        menuOpen = false
                        onShowDetail()
                    },
                )
            }
        }
    }
}

@Composable
private fun RenameDeviceDialog(
    group: DeviceRemoteGroup,
    onDismiss: () -> Unit,
    onSave: (String) -> Unit,
) {
    var draft by remember(group.groupKey) { mutableStateOf(group.alias) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface2,
        title = { Text("设置设备备注名", color = Tx, fontSize = 16.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it.take(RemoteGrouping.MAX_ALIAS_CHARS) },
                    singleLine = true,
                    placeholder = { Text("例如：公司主力机、家里台式机", color = Tx3, fontSize = 13.sp) },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    text = "原主机名：${group.host}（仅保存在本机，留空恢复默认）",
                    color = Tx3,
                    fontSize = 11.5.sp,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onSave(draft) }) {
                Text("保存", color = Accent)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text("取消", color = Tx2)
            }
        },
    )
}

@Composable
private fun RemoteDetailDialog(
    group: DeviceRemoteGroup,
    entry: RemoteEntryItem,
    onDismiss: () -> Unit,
) {
    val link = entry.link
    val statusLabel = when {
        link.stale -> "旧快照（上次拉取失败）"
        !link.enabled -> "电脑端未开启"
        else -> "可访问"
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface2,
        title = {
            Text(
                text = "${group.displayTitle} · ${link.label.ifBlank { link.kind.name }}",
                color = Tx,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                RemoteDetailRow("状态", statusLabel)
                RemoteDetailRow("脱敏地址", entry.summary)
                if (link.accountHint.isNotBlank()) {
                    RemoteDetailRow("账号提示", link.accountHint)
                }
                RemoteDetailRow("原主机名", group.host)
                if (group.source.isNotBlank()) {
                    RemoteDetailRow("来源标识", "#${group.source.take(8)}")
                }
                RemoteDetailRow("更新时间", formatRemoteTime(link.updatedAt))
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "出于安全考虑，含会话参数的原始链接不在此展示。",
                    color = Tx3,
                    fontSize = 11.sp,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text("关闭", color = Accent)
            }
        },
    )
}

@Composable
private fun RemoteDetailRow(label: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(label, color = Tx3, fontSize = 12.sp)
        Spacer(Modifier.width(12.dp))
        Text(
            text = value,
            color = Tx,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun RemoteBadge(text: String, color: Color) {
    Box(
        modifier = Modifier
            .background(color.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(text = text, color = color, fontSize = 10.sp, fontWeight = FontWeight.Medium)
    }
}

internal fun remoteUrlHash(url: String): String = RemoteGrouping.urlHash(url)

private fun openRemoteInBrowser(context: Context, link: RemoteLinkSnapshot, chooser: Boolean): Boolean {
    if (!SyncMerge.isValidRemoteUrl(link.kind, link.url)) {
        Toast.makeText(context, "链接未通过安全域名校验，已拦截", Toast.LENGTH_SHORT).show()
        return false
    }
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(link.url)).apply {
        addCategory(Intent.CATEGORY_BROWSABLE)
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    val target = if (chooser) Intent.createChooser(intent, "选择浏览器打开") else intent
    return try {
        context.startActivity(target)
        true
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, "未找到可用的浏览器应用", Toast.LENGTH_SHORT).show()
        false
    } catch (_: Exception) {
        Toast.makeText(context, "无法打开链接，可尝试复制后粘贴到浏览器", Toast.LENGTH_SHORT).show()
        false
    }
}

private fun copyRemoteLink(context: Context, url: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    if (cm == null) {
        Toast.makeText(context, "剪贴板不可用", Toast.LENGTH_SHORT).show()
        return
    }
    cm.setPrimaryClip(ClipData.newPlainText("remote-link", url))
    Toast.makeText(context, "已复制远程链接（含敏感会话参数，请勿分享）", Toast.LENGTH_SHORT).show()
}

private fun formatRemoteTime(unixSec: Long): String {
    if (unixSec <= 0L) return "未知"
    val fmt = SimpleDateFormat("MM-dd HH:mm", Locale.getDefault())
    return fmt.format(Date(unixSec * 1000L))
}

private fun formatShortClock(unixSec: Long): String {
    if (unixSec <= 0L) return ""
    val fmt = SimpleDateFormat("HH:mm", Locale.getDefault())
    return fmt.format(Date(unixSec * 1000L))
}
