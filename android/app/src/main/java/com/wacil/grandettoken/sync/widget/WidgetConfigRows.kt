package com.wacil.grandettoken.sync.widget

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.Accent
import com.wacil.grandettoken.sync.Surface2
import com.wacil.grandettoken.sync.channelLogoRes
import com.wacil.grandettoken.sync.sync.ChannelKind

@Composable
internal fun WidgetSelectedRow(
    index: Int,
    total: Int,
    option: WidgetOption,
    label: String,
    saving: Boolean,
    onMove: (Int) -> Unit,
    onRemove: () -> Unit,
) {
    val entry = option.entry
    val logo = channelLogoRes(entry.platformId)
    Surface(
        color = MaterialTheme.colorScheme.surface,
        shape = RoundedCornerShape(11.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 10.dp, end = 4.dp, top = 5.dp, bottom = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "${index + 1}",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(end = 7.dp),
            )
            Box(
                modifier = Modifier
                    .size(24.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .background(Surface2),
                contentAlignment = Alignment.Center,
            ) {
                if (logo != null) {
                    Image(
                        painter = painterResource(logo),
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                } else {
                    Text(
                        text = entry.name.take(1).uppercase(),
                        color = Accent,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    entry.name,
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "$label · ${option.valueText}",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(
                onClick = { onMove(-1) },
                enabled = !saving && index > 0,
                modifier = Modifier
                    .size(38.dp)
                    .semantics { contentDescription = "上移 ${entry.name}" },
            ) { Text("↑", fontSize = 14.sp) }
            IconButton(
                onClick = { onMove(1) },
                enabled = !saving && index < total - 1,
                modifier = Modifier
                    .size(38.dp)
                    .semantics { contentDescription = "下移 ${entry.name}" },
            ) { Text("↓", fontSize = 14.sp) }
            IconButton(
                onClick = onRemove,
                enabled = !saving,
                modifier = Modifier
                    .size(38.dp)
                    .semantics { contentDescription = "移除 ${entry.name}" },
            ) { Text("×", color = MaterialTheme.colorScheme.error, fontSize = 15.sp) }
        }
    }
}

@Composable
internal fun WidgetOptionGroup(
    platformId: String,
    group: List<WidgetOption>,
    selectedKeys: List<String>,
    saving: Boolean,
    labelOf: (WidgetOption) -> String,
    onToggle: (String, Boolean) -> Unit,
) {
    val title = group.first().entry.name
    val type = when {
        platformId == "codex" || platformId.substringBefore(':') == "antigravity" -> "配额型 · 可多选窗口"
        platformId == "opencode-go" -> "配额型 · 月额度"
        group.first().channel?.kind == ChannelKind.Quota -> "配额型"
        group.first().channel?.kind == ChannelKind.Points -> "积分型"
        else -> "金额型"
    }
    Text(
        "$title · $type",
        color = MaterialTheme.colorScheme.onSurface,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = Modifier.padding(top = 4.dp),
    )
    group.forEach { option ->
        val entry = option.entry
        val checked = entry.entryKey in selectedKeys
        val unavailable = !checked && !option.available
        val rowClickable = !saving && !unavailable
        Surface(
            color = if (checked) {
                MaterialTheme.colorScheme.primary.copy(alpha = 0.10f)
            } else {
                MaterialTheme.colorScheme.surface
            },
            shape = RoundedCornerShape(10.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = rowClickable) {
                        onToggle(entry.entryKey, !checked)
                    }
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Checkbox(
                    checked = checked,
                    onCheckedChange = { onToggle(entry.entryKey, it) },
                    enabled = rowClickable,
                )
                Text(
                    labelOf(option),
                    modifier = Modifier.weight(1f),
                    color = if (unavailable) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    option.valueText,
                    color = if (option.available) {
                        MaterialTheme.colorScheme.onSurface
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
    }
}
