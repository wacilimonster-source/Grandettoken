package com.wacil.grandettoken.sync

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.DeviceRemoteGroup
import com.wacil.grandettoken.sync.sync.DeviceRemoteStatus
import com.wacil.grandettoken.sync.sync.RemoteEntryItem
import com.wacil.grandettoken.sync.sync.RemoteLinkKind

@Composable
internal fun DeviceGroupCard(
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
        colors = CardDefaults.cardColors(containerColor = Surface1),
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
                            .size(44.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .clickable(role = Role.Button) { menuOpen = true }
                            .semantics { contentDescription = "更多操作" },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("⋯", color = Tx2, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    }
                    DropdownMenu(
                        expanded = menuOpen,
                        onDismissRequest = { menuOpen = false },
                        containerColor = Surface2,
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
            .clickable(
                enabled = canUse,
                role = Role.Button,
                onClickLabel = "打开远程控制",
                onClick = onPrimaryOpen,
            )
            .padding(start = 14.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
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
                contentColor = OnAccent,
                disabledContainerColor = Surface2,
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
                    .size(44.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button) { menuOpen = true }
                    .semantics { contentDescription = "更多操作" },
                contentAlignment = Alignment.Center,
            ) {
                Text("⋯", color = Tx2, fontSize = 17.sp, fontWeight = FontWeight.Bold)
            }
            DropdownMenu(
                expanded = menuOpen,
                onDismissRequest = { menuOpen = false },
                containerColor = Surface2,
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
