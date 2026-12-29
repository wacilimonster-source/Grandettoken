package com.wacil.grandettoken.sync

import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.pm.PackageInfoCompat
import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.Decimal
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

// 全端统一的深石墨 + 鼠尾草灰绿设计令牌（与 PC `app/desktop/src/theme.rs::DARK` 一致）。
internal val Canvas = Color(0xFF15181B)
internal val Surface1 = Color(0xFF1D2125)
internal val Surface2 = Color(0xFF262B30)
internal val Surface3 = Color(0xFF2E343A)
internal val Line = Color(0xFF30363B)
internal val Line2 = Color(0xFF3A4147)
internal val Tx = Color(0xFFF0F2ED)
internal val Tx2 = Color(0xFFAFB8BB)
internal val Tx3 = Color(0xFF97A2A7)
internal val Tx4 = Color(0xFF89959A)
internal val Ok = Color(0xFF8BC9A2)
internal val Warn = Color(0xFFEDC185)
internal val Bad = Color(0xFFEF9D94)
internal val Accent = Color(0xFFD3E6A3)
internal val OnAccent = Color(0xFF25301C)
internal val WarningText = Color(0xFFF0C67A)

internal val TabularNumStyle = TextStyle(fontFeatureSettings = "tnum")

@Composable
internal fun GrandettokenTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Accent,
            onPrimary = OnAccent,
            primaryContainer = Accent.copy(alpha = 0.16f),
            onPrimaryContainer = Accent,
            secondary = Ok,
            onSecondary = Color(0xFF10261A),
            background = Canvas,
            onBackground = Tx,
            surface = Surface1,
            onSurface = Tx,
            surfaceVariant = Surface2,
            onSurfaceVariant = Tx2,
            surfaceContainerLowest = Canvas,
            surfaceContainerLow = Surface1,
            surfaceContainer = Surface1,
            surfaceContainerHigh = Surface2,
            surfaceContainerHighest = Surface3,
            outline = Line,
            outlineVariant = Line2,
            error = Bad,
            onError = Color(0xFF2E1210),
        ),
        content = content,
    )
}

internal object NavIcons {
    /** 面板（四格仪表图标） */
    val Panel: ImageVector by lazy {
        ImageVector.Builder("Panel", 24.dp, 24.dp, 24f, 24f).apply {
            val stroke = SolidColor(Color.White)
            path(
                stroke = stroke,
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                // 左上
                moveTo(4f, 4f); lineTo(10f, 4f); lineTo(10f, 10f); lineTo(4f, 10f); close()
                // 右上
                moveTo(14f, 4f); lineTo(20f, 4f); lineTo(20f, 10f); lineTo(14f, 10f); close()
                // 左下
                moveTo(4f, 14f); lineTo(10f, 14f); lineTo(10f, 20f); lineTo(4f, 20f); close()
                // 右下
                moveTo(14f, 14f); lineTo(20f, 14f); lineTo(20f, 20f); lineTo(14f, 20f); close()
            }
        }.build()
    }

    /** 远程控制（桌面显示器 + 底座） */
    val Remote: ImageVector by lazy {
        ImageVector.Builder("Remote", 24.dp, 24.dp, 24f, 24f).apply {
            val stroke = SolidColor(Color.White)
            path(
                stroke = stroke,
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(3f, 5f); lineTo(21f, 5f); lineTo(21f, 16f); lineTo(3f, 16f); close()
                moveTo(9f, 20f); lineTo(15f, 20f)
                moveTo(12f, 16f); lineTo(12f, 20f)
            }
        }.build()
    }

    /** 设置（滑块控制台） */
    val Settings: ImageVector by lazy {
        ImageVector.Builder("Settings", 24.dp, 24.dp, 24f, 24f).apply {
            val stroke = SolidColor(Color.White)
            path(
                stroke = stroke,
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 7f); lineTo(20f, 7f)
                moveTo(4f, 12f); lineTo(20f, 12f)
                moveTo(4f, 17f); lineTo(20f, 17f)
            }
            path(fill = SolidColor(Color.White), pathFillType = PathFillType.NonZero) {
                // 三颗滑块节点
                moveTo(9f, 5.2f); horizontalLineToRelative(3f); verticalLineToRelative(3.6f); horizontalLineToRelative(-3f); close()
                moveTo(14f, 10.2f); horizontalLineToRelative(3f); verticalLineToRelative(3.6f); horizontalLineToRelative(-3f); close()
                moveTo(7f, 15.2f); horizontalLineToRelative(3f); verticalLineToRelative(3.6f); horizontalLineToRelative(-3f); close()
            }
        }.build()
    }

    /** 排序（三道阶梯线） */
    val Sort: ImageVector by lazy {
        ImageVector.Builder("Sort", 24.dp, 24.dp, 24f, 24f).apply {
            val stroke = SolidColor(Color.White)
            path(
                stroke = stroke,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4f, 7f); lineTo(20f, 7f)
                moveTo(7f, 12f); lineTo(17f, 12f)
                moveTo(10f, 17f); lineTo(14f, 17f)
            }
        }.build()
    }
}

@Composable
internal fun SectionTitle(text: String) {
    Text(
        text = text,
        color = Tx3,
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 0.8.sp,
        modifier = Modifier.padding(top = 6.dp, start = 2.dp),
    )
}

@Composable
internal fun Banner(title: String, body: String, tone: Color) {
    Box(
        Modifier
            .fillMaxWidth()
            .background(tone.copy(alpha = 0.09f), RoundedCornerShape(10.dp))
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = tone, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            Text(body, color = Tx2, fontSize = 11.sp, lineHeight = 16.sp)
        }
    }
}

@Composable
internal fun DetailRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(label, color = Tx3, fontSize = 12.sp)
        Text(value, color = Tx2, fontSize = 12.sp, fontWeight = FontWeight.Medium, style = TabularNumStyle)
    }
}

@Composable
internal fun SettingsSwitchRow(
    label: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, color = Tx, fontSize = 13.sp)
        Spacer(Modifier.weight(1f))
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = OnAccent,
                checkedTrackColor = Accent,
                uncheckedThumbColor = Tx3,
                uncheckedTrackColor = Surface2,
                uncheckedBorderColor = Line2,
            ),
        )
    }
}

@Composable
internal fun SettingsActionRow(label: String, color: Color, onClick: () -> Unit) {
    TextButton(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth(),
        contentPadding = PaddingValues(horizontal = 2.dp, vertical = 2.dp),
    ) {
        Text(label, color = color, fontSize = 13.sp, modifier = Modifier.fillMaxWidth())
    }
}

internal val CardBorder = BorderStroke(1.dp, Line)

internal fun versionLabel(context: Context): String {
    return try {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        "${info.versionName ?: "—"} (${PackageInfoCompat.getLongVersionCode(info)})"
    } catch (_: Exception) {
        "—"
    }
}

internal fun channelValue(ch: ChannelSnapshot): String = when (ch.kind) {
    ChannelKind.Quota -> Decimal.display(ch.percent, "%")
    ChannelKind.Points -> Decimal.display(ch.remaining, ch.unit, points = true)
    ChannelKind.Money -> Decimal.display(ch.remaining, ch.unit)
}

internal fun channelFraction(ch: ChannelSnapshot): Float? {
    if (ch.kind == ChannelKind.Quota) {
        val p = Decimal.parseMicros(ch.percent) ?: return null
        return (p.toDouble() / 1_000_000.0 / 100.0).coerceIn(0.0, 1.0).toFloat()
    }
    if (ch.kind == ChannelKind.Money) {
        val remaining = Decimal.parseMicros(ch.remaining) ?: return null
        val total = Decimal.parseMicros(ch.total) ?: return null
        if (total <= 0) return null
        return (remaining.toDouble() / total.toDouble()).coerceIn(0.0, 1.0).toFloat()
    }
    return null
}

internal fun kindLabel(kind: ChannelKind): String = when (kind) {
    ChannelKind.Money -> "金额型"
    ChannelKind.Quota -> "配额型"
    ChannelKind.Points -> "积分型"
}

internal fun formatDate(ts: Long): String =
    if (ts <= 0) "—" else SimpleDateFormat("MM-dd HH:mm", Locale.getDefault()).format(Date(ts * 1000))
