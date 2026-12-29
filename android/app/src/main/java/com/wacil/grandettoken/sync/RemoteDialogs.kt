package com.wacil.grandettoken.sync

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.DeviceRemoteGroup
import com.wacil.grandettoken.sync.sync.RemoteEntryItem
import com.wacil.grandettoken.sync.sync.RemoteGrouping
import com.wacil.grandettoken.sync.sync.RemoteLinkSnapshot
import com.wacil.grandettoken.sync.sync.SyncMerge
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@Composable
internal fun RenameDeviceDialog(
    group: DeviceRemoteGroup,
    onDismiss: () -> Unit,
    onSave: (String) -> Unit,
) {
    var draft by remember(group.groupKey) { mutableStateOf(group.alias) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface1,
        title = { Text("设置设备备注名", color = Tx, fontSize = 16.sp, fontWeight = FontWeight.SemiBold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it.take(RemoteGrouping.MAX_ALIAS_CHARS) },
                    singleLine = true,
                    placeholder = { Text("例如：公司主力机、家里台式机", color = Tx3, fontSize = 13.sp) },
                    supportingText = {
                        Text(
                            "${draft.length}/${RemoteGrouping.MAX_ALIAS_CHARS}",
                            color = Tx3,
                            fontSize = 10.5.sp,
                        )
                    },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { onSave(draft) }),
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
            TextButton(onClick = { onSave(draft) }) { Text("保存", color = Accent) }
        },
        dismissButton = {
            Row {
                if (draft.isNotEmpty()) {
                    TextButton(onClick = { draft = "" }) { Text("重置默认", color = Tx3) }
                }
                TextButton(onClick = onDismiss) { Text("取消", color = Tx2) }
            }
        },
    )
}

@Composable
internal fun RemoteDetailDialog(
    group: DeviceRemoteGroup,
    entry: RemoteEntryItem,
    onOpen: () -> Unit,
    onCopy: () -> Unit,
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
        containerColor = Surface1,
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
                DetailRow("状态", statusLabel)
                DetailRow("脱敏地址", entry.summary)
                if (link.accountHint.isNotBlank()) DetailRow("账号提示", link.accountHint)
                DetailRow("原主机名", group.host)
                if (group.source.isNotBlank()) DetailRow("来源标识", "#${group.source.take(8)}")
                DetailRow("更新时间", formatRemoteTime(link.updatedAt))
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "出于安全考虑，含会话参数的原始链接不在此展示。",
                    color = Tx3,
                    fontSize = 11.sp,
                )
            }
        },
        confirmButton = {
            if (entry.canUse) {
                TextButton(onClick = onOpen) { Text("打开", color = Accent) }
            } else {
                TextButton(onClick = onDismiss) { Text("关闭", color = Accent) }
            }
        },
        dismissButton = {
            Row {
                if (entry.canUse) {
                    TextButton(onClick = onCopy) { Text("复制链接", color = Tx2) }
                    TextButton(onClick = onDismiss) { Text("关闭", color = Tx3) }
                }
            }
        },
    )
}

@Composable
internal fun RemoteBadge(text: String, color: Color) {
    Box(
        modifier = Modifier
            .background(color.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(text = text, color = color, fontSize = 10.sp, fontWeight = FontWeight.Medium)
    }
}

internal fun remoteUrlHash(url: String): String = RemoteGrouping.urlHash(url)

internal fun openRemoteInBrowser(context: Context, link: RemoteLinkSnapshot, chooser: Boolean): Boolean {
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

internal fun copyRemoteLink(context: Context, url: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    if (cm == null) {
        Toast.makeText(context, "剪贴板不可用", Toast.LENGTH_SHORT).show()
        return
    }
    val clip = ClipData.newPlainText("remote-link", url).apply {
        if (Build.VERSION.SDK_INT >= 33) {
            description.extras = PersistableBundle().apply {
                putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            }
        }
    }
    cm.setPrimaryClip(clip)
    Toast.makeText(context, "已复制远程链接（含敏感会话参数，请勿分享）", Toast.LENGTH_SHORT).show()
}

internal fun formatRemoteTime(unixSec: Long): String {
    if (unixSec <= 0L) return "未知"
    return SimpleDateFormat("MM-dd HH:mm", Locale.getDefault()).format(Date(unixSec * 1000L))
}

internal fun formatShortClock(unixSec: Long): String {
    if (unixSec <= 0L) return ""
    return SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(unixSec * 1000L))
}
