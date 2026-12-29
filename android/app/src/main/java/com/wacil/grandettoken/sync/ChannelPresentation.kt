package com.wacil.grandettoken.sync

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.Decimal
import java.time.OffsetDateTime

@Composable
internal fun ChannelCard(
    ch: ChannelSnapshot,
    now: Long,
    reordering: Boolean,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onDetail: () -> Unit,
    onMove: (Int) -> Unit,
) {
    val freshness = ChannelFreshness.state(ch, now)
    val lowQuota = ch.kind == ChannelKind.Quota && (Decimal.parseMicros(ch.percent) ?: 100_000_000L) <= 20_000_000L
    val critQuota = ch.kind == ChannelKind.Quota && (Decimal.parseMicros(ch.percent) ?: 100_000_000L) <= 10_000_000L
    val tone = when {
        freshness == ChannelFreshness.State.Failed || critQuota -> Bad
        freshness != ChannelFreshness.State.Fresh || lowQuota -> Warn
        else -> Ok
    }
    val valueColor = when {
        freshness != ChannelFreshness.State.Fresh -> Tx3
        critQuota -> Bad
        lowQuota -> Warn
        else -> Tx
    }
    val border = when {
        freshness == ChannelFreshness.State.Failed || critQuota -> BorderStroke(1.dp, Bad.copy(alpha = 0.35f))
        freshness != ChannelFreshness.State.Fresh || lowQuota -> BorderStroke(1.dp, Warn.copy(alpha = 0.32f))
        else -> CardBorder
    }

    Card(
        colors = CardDefaults.cardColors(containerColor = Surface1),
        border = border,
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(
                    enabled = !reordering,
                    role = Role.Button,
                    onClickLabel = "查看渠道详情",
                    onClick = onDetail,
                )
                .padding(horizontal = 12.dp, vertical = 12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChannelLogo(ch)
                Spacer(Modifier.width(10.dp))
                Column(Modifier.weight(1f)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = ch.name,
                            color = Tx,
                            fontSize = 13.5.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(8.dp))
                        val valueText = channelValue(ch)
                        val tilde = if (
                            freshness != ChannelFreshness.State.Fresh &&
                            valueText != "——" &&
                            valueText != "—"
                        ) "~" else ""
                        Text(
                            text = "$tilde$valueText",
                            color = valueColor,
                            fontSize = 19.sp,
                            fontWeight = FontWeight.Bold,
                            style = TabularNumStyle,
                            maxLines = 1,
                        )
                    }
                    Spacer(Modifier.height(3.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(6.dp).background(tone, RoundedCornerShape(99.dp)))
                        Spacer(Modifier.width(5.dp))
                        val segments = buildList {
                            var hasActionable = false
                            if (ch.kind == ChannelKind.Points) {
                                formatExpiryTag(ch, now)?.let {
                                    add(it)
                                    hasActionable = true
                                }
                            } else if (ch.kind == ChannelKind.Quota) {
                                val mainWin = ch.windows.firstOrNull { it.main } ?: ch.windows.firstOrNull()
                                mainWin?.resetText?.takeIf { it.isNotBlank() }?.let {
                                    add(formatQuotaResetText(it, now))
                                    hasActionable = true
                                }
                                if (ch.platformId.substringBefore(':') == "antigravity") {
                                    ch.windows.firstOrNull { it.key == "gemini-5h" }?.remainPercent?.let {
                                        add("G5h剩 ${Decimal.display(it, "%")}")
                                        hasActionable = true
                                    }
                                }
                            }
                            if (!hasActionable) add(kindLabel(ch.kind))
                            ChannelFreshness.timeLabel(ch, now)?.let { add(it) }
                        }
                        Text(
                            text = segments.joinToString(" · "),
                            color = Tx3,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        if (ch.day != null && ch.kind == ChannelKind.Money) {
                            Spacer(Modifier.width(6.dp))
                            Text(
                                text = "今日 ${Decimal.display(ch.day, ch.unit, false)}",
                                color = Tx3,
                                fontSize = 10.5.sp,
                                style = TabularNumStyle,
                            )
                        }
                    }
                }
                if (reordering) {
                    Spacer(Modifier.width(4.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                        IconButton(
                            onClick = { onMove(-1) },
                            enabled = canMoveUp,
                            modifier = Modifier
                                .size(44.dp)
                                .semantics { contentDescription = "上移 ${ch.name}" },
                        ) {
                            Text("↑", fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = if (canMoveUp) Accent else Tx4)
                        }
                        IconButton(
                            onClick = { onMove(1) },
                            enabled = canMoveDown,
                            modifier = Modifier
                                .size(44.dp)
                                .semantics { contentDescription = "下移 ${ch.name}" },
                        ) {
                            Text("↓", fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = if (canMoveDown) Accent else Tx4)
                        }
                    }
                }
            }
            channelFraction(ch)?.let { fraction ->
                Spacer(Modifier.height(9.dp))
                ChannelProgress(fraction, tone)
            }
        }
    }
}

internal fun formatExpiryTag(ch: ChannelSnapshot, now: Long): String? {
    if (ch.expiring.isEmpty()) return null
    val upcoming = ch.expiring.filter { it.at > now }.minByOrNull { it.at }
    return if (upcoming != null) "${SemanticDate.label(upcoming.at, now)}到期" else "已过期"
}

internal fun formatQuotaResetText(raw: String, now: Long): String {
    val ts = runCatching { OffsetDateTime.parse(raw.trim()).toEpochSecond() }.getOrNull()
        ?: return raw
    return if (ts <= now) "待刷新" else "${SemanticDate.label(ts, now)}重置"
}

@Composable
internal fun ChannelProgress(fraction: Float, color: Color) {
    Box(
        Modifier
            .fillMaxWidth()
            .height(4.dp)
            .clip(RoundedCornerShape(99.dp))
            .background(Surface2),
    ) {
        if (fraction > 0f) {
            Box(
                Modifier
                    .fillMaxWidth(fraction.coerceIn(0f, 1f))
                    .height(4.dp)
                    .background(color, RoundedCornerShape(99.dp)),
            )
        }
    }
}

internal fun channelLogoRes(platformId: String): Int? = when (platformId.substringBefore(':')) {
    "deepseek" -> R.drawable.channel_deepseek
    "codex" -> R.drawable.channel_codex
    "trae" -> R.drawable.channel_trae
    "opencode-go" -> R.drawable.channel_opencode
    "workbuddy", "workbuddy-ai" -> R.drawable.channel_workbuddy
    "qoder", "qoder-cn" -> R.drawable.channel_qoder
    "antigravity" -> R.drawable.channel_antigravity
    else -> null
}

@Composable
private fun ChannelLogo(ch: ChannelSnapshot) {
    val logo = channelLogoRes(ch.platformId)
    Box(
        Modifier
            .size(34.dp)
            .clip(RoundedCornerShape(9.dp))
            .background(Surface2),
        contentAlignment = Alignment.Center,
    ) {
        if (logo != null) {
            Image(painterResource(logo), contentDescription = null, modifier = Modifier.size(26.dp))
        } else {
            Text(ch.name.take(2).uppercase(), color = Accent, fontSize = 11.sp, fontWeight = FontWeight.Bold)
        }
    }
}
