package com.wacil.grandettoken.sync

import androidx.compose.foundation.Canvas as DrawCanvas
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.Decimal
import com.wacil.grandettoken.sync.sync.HistoryPoint
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChannelDetailScreen(
    ch: ChannelSnapshot,
    now: Long,
    modifier: Modifier = Modifier,
    loggedIn: Boolean = false,
    backgroundMinutes: Int = 15,
    refreshing: Boolean = false,
    onRefresh: () -> Unit = {},
    onBack: () -> Unit,
) {
    var period by rememberSaveable(ch.platformId) { mutableIntStateOf(0) }
    val freshness = ChannelFreshness.state(ch, now)
    val periods = listOf("今日" to ch.day, "本周" to ch.week, "本月" to ch.month)
    Scaffold(
        modifier = modifier,
        containerColor = Canvas,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text(ch.name, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text("${kindLabel(ch.kind)} · 只读同步", color = Tx3, fontSize = 10.5.sp)
                    }
                },
                navigationIcon = { TextButton(onClick = onBack) { Text("‹ 返回", color = Accent, fontSize = 13.sp) } },
                actions = {
                    IconButton(
                        onClick = onRefresh,
                        enabled = !refreshing,
                        modifier = Modifier.semantics { contentDescription = "刷新同步组" },
                    ) {
                        if (refreshing) {
                            CircularProgressIndicator(
                                color = Accent,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(16.dp),
                            )
                        } else {
                            Text("↻", color = Tx2, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = Surface1, titleContentColor = Tx),
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.padding(padding).fillMaxSize(),
            contentPadding = PaddingValues(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (freshness != ChannelFreshness.State.Fresh) {
                item {
                    val title = when (freshness) {
                        ChannelFreshness.State.Failed -> "取数失败"
                        ChannelFreshness.State.Never -> "从未成功更新"
                        else -> "数据较旧"
                    }
                    val body = when (freshness) {
                        ChannelFreshness.State.Failed ->
                            ChannelFreshness.ageLabel(ch, now, 60)?.let { "数字仍是 ${it}成功取到的结果。" }
                                ?: "数字仍是上一次成功取到的结果。"
                        ChannelFreshness.State.Stale ->
                            ChannelFreshness.ageLabel(ch, now, ChannelFreshness.STALE_SECONDS)
                                ?.let { "保留 ${it}的快照,以更新时间为准。" }
                                ?: "保留最后一次成功的快照,以更新时间为准。"
                        else -> "还没有成功取到过数据。"
                    }
                    Banner(title, body, Warn)
                }
            }
            item {
                Card(
                    colors = CardDefaults.cardColors(containerColor = Surface1),
                    border = CardBorder,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(Modifier.padding(16.dp)) {
                        Text(
                            when (ch.kind) {
                                ChannelKind.Money -> "当前余额"
                                ChannelKind.Quota -> "剩余额度"
                                ChannelKind.Points -> "当前积分"
                            },
                            color = Tx3,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(5.dp))
                        Text(
                            channelValue(ch),
                            color = Tx,
                            fontSize = 32.sp,
                            fontWeight = FontWeight.Bold,
                            style = TabularNumStyle,
                        )
                        channelFraction(ch)?.let {
                            Spacer(Modifier.height(12.dp))
                            ChannelProgress(it, Accent)
                        }
                    }
                }
            }
            if (ch.kind != ChannelKind.Quota) {
                item {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        periods.forEachIndexed { index, entry ->
                            val selected = period == index
                            FilterChip(
                                selected = selected,
                                onClick = { period = index },
                                label = { Text(entry.first, fontSize = 12.sp) },
                                colors = FilterChipDefaults.filterChipColors(
                                    containerColor = Surface1,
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
                    }
                }
                item {
                    Card(
                        colors = CardDefaults.cardColors(containerColor = Surface1),
                        border = CardBorder,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(Modifier.padding(14.dp)) {
                            Text(
                                "${periods[period].first}${if (ch.kind == ChannelKind.Points) "变动" else "消耗"}",
                                color = Tx3,
                                fontSize = 11.sp,
                            )
                            Text(
                                Decimal.display(periods[period].second, ch.unit, ch.kind == ChannelKind.Points),
                                color = Tx,
                                fontSize = 22.sp,
                                fontWeight = FontWeight.SemiBold,
                                style = TabularNumStyle,
                            )
                            if (ch.estimated) {
                                Text("该值按本机快照差值统计，未运行电脑期间可能有缺口。", color = Tx3, fontSize = 11.sp)
                            }
                        }
                    }
                }
            }
            if (ch.windows.isNotEmpty()) {
                item {
                    DetailCard("额度窗口") {
                        ch.windows.forEachIndexed { idx, window ->
                            val resetLabel = window.resetText?.takeIf { it.isNotBlank() }?.let {
                                formatQuotaResetText(it, now)
                            }
                            DetailRow(
                                window.label,
                                listOfNotNull(Decimal.display(window.remainPercent, "%"), resetLabel).joinToString(" · "),
                            )
                            val pctMicros = Decimal.parseMicros(window.remainPercent)
                            if (pctMicros != null) {
                                val frac = (pctMicros.toDouble() / 100_000_000.0).coerceIn(0.0, 1.0).toFloat()
                                val barColor = when {
                                    pctMicros <= 10_000_000L -> Bad
                                    pctMicros <= 20_000_000L -> Warn
                                    else -> Accent
                                }
                                Spacer(Modifier.height(5.dp))
                                ChannelProgress(frac, barColor)
                            }
                            if (idx < ch.windows.lastIndex) Spacer(Modifier.height(10.dp))
                        }
                    }
                }
            }
            if (ch.expiring.isNotEmpty()) {
                item {
                    DetailCard("到期批次") {
                        ch.expiring.sortedBy { it.at }.forEach { expiry ->
                            DetailRow(
                                "${SemanticDate.label(expiry.at, now)} · ${formatDate(expiry.at)}",
                                Decimal.display(expiry.amount, ch.unit, ch.kind == ChannelKind.Points),
                            )
                            Spacer(Modifier.height(8.dp))
                        }
                    }
                }
            }
            item { HistoryCard(ch.history, ch.unit, points = ch.kind == ChannelKind.Points) }
            item {
                DetailCard("数据说明") {
                    DetailRow("数据来源", "同步组")
                    Spacer(Modifier.height(8.dp))
                    DetailRow("合并方式", "同一渠道取最新")
                    Spacer(Modifier.height(8.dp))
                    DetailRow("最后成功更新", formatDate(ch.updatedAt))
                    Spacer(Modifier.height(8.dp))
                    DetailRow("前台刷新", if (loggedIn) "60 秒" else "5 分钟")
                    Spacer(Modifier.height(8.dp))
                    DetailRow("后台刷新", "$backgroundMinutes 分钟")
                    Spacer(Modifier.height(8.dp))
                    DetailRow(
                        "数据状态",
                        when (freshness) {
                            ChannelFreshness.State.Fresh -> "正常"
                            ChannelFreshness.State.Failed -> "取数失败"
                            ChannelFreshness.State.Stale -> "数据较旧"
                            ChannelFreshness.State.Never -> "从未更新"
                        },
                    )
                    if (ch.errorCode != null) {
                        Spacer(Modifier.height(8.dp))
                        DetailRow("错误码", ch.errorCode)
                    }
                    Spacer(Modifier.height(8.dp))
                    Text("手机展示只读快照,不会修改渠道配置。", color = Tx3, fontSize = 11.sp)
                }
            }
        }
    }
}

@Composable
private fun DetailCard(title: String, content: @Composable () -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = Surface1),
        border = CardBorder,
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp)) {
            Text(title, color = Tx, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(12.dp))
            content()
        }
    }
}

@Composable
private fun HistoryCard(history: List<HistoryPoint>, unit: String, points: Boolean) {
    val usable = history.filter { it.unit == unit }
    val useBalance = usable.any { Decimal.parseMicros(it.balance) != null }
    val zone: ZoneId = usable.maxByOrNull { it.periodStart }?.let { runCatching { ZoneOffset.of(it.timeZone) }.getOrNull() } ?: ZoneId.systemDefault()
    val days = (6 downTo 0).map { LocalDate.now(zone).minusDays(it.toLong()) }
    val byDay = usable.mapNotNull { point ->
        val pointZone = runCatching { ZoneOffset.of(point.timeZone) }.getOrElse { zone }
        runCatching { Instant.ofEpochSecond(point.periodStart).atZone(pointZone).toLocalDate() to point }.getOrNull()
    }.groupBy({ it.first }, { it.second }).mapValues { (_, points) -> points.maxByOrNull { it.revisedAt } }
    val values = days.map { day -> byDay[day]?.let { Decimal.parseMicros(if (useBalance) it.balance else it.spent)?.toDouble() } }
    val existing = values.filterNotNull()
    DetailCard(if (useBalance) "近 7 天余额" else "近 7 天消耗") {
        if (existing.isEmpty()) {
            Text("暂无可展示的历史记录", color = Tx3, fontSize = 12.sp)
        } else {
            val min = existing.minOrNull() ?: 0.0
            val max = existing.maxOrNull() ?: 0.0
            val missing = values.count { it == null }
            val incomplete = usable.count { !it.complete }
            val maxStr = Decimal.display(formatMicrosDecimal(max), unit, points)
            val minStr = Decimal.display(formatMicrosDecimal(min), unit, points)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    buildString {
                        if (missing > 0) append("$missing 天无数据,曲线断开")
                        else append("按每日记录展示")
                        if (incomplete > 0) append(" · $incomplete 天不完整")
                    },
                    color = Tx3,
                    fontSize = 11.sp,
                )
                Text(
                    if (max == min) maxStr else "$minStr ~ $maxStr",
                    color = Tx3,
                    fontSize = 11.sp,
                    style = TabularNumStyle,
                )
            }
            Spacer(Modifier.height(8.dp))
            DrawCanvas(Modifier.fillMaxWidth().height(96.dp).semantics { contentDescription = "近七天趋势,$missing 天没有数据" }) {
                val pad = 6.dp.toPx()
                val width = size.width - pad * 2
                val height = size.height - pad * 2
                drawLine(Line, Offset(pad, size.height - pad), Offset(size.width - pad, size.height - pad), strokeWidth = 1.dp.toPx())
                fun position(index: Int, value: Double): Offset =
                    Offset(pad + width * index / 6f, pad + height * normalizeSeriesY(value, min, max))
                values.forEachIndexed { index, value ->
                    if (value != null) {
                        val here = position(index, value)
                        if (index > 0 && values[index - 1] != null) drawLine(Accent, position(index - 1, values[index - 1]!!), here, strokeWidth = 2.dp.toPx(), cap = StrokeCap.Round)
                        drawCircle(Accent, radius = 3.dp.toPx(), center = here)
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                days.forEach { Text("${it.monthValue}/${it.dayOfMonth}", color = Tx3, fontSize = 11.sp, style = TabularNumStyle) }
            }
            Spacer(Modifier.height(10.dp))
            usable.sortedByDescending { it.periodStart }.take(3).forEach { point ->
                DetailRow(formatDate(point.periodStart), Decimal.display(if (useBalance) point.balance else point.spent, unit, points))
                Spacer(Modifier.height(6.dp))
            }
        }
    }
}

/** 将数值映射到图表垂直比例 [0f=顶部, 1f=底部]；非零常值居中绘制，避免贴底误读为零。 */
internal fun normalizeSeriesY(value: Double, min: Double, max: Double): Float = when {
    max > min -> ((max - value) / (max - min)).toFloat().coerceIn(0f, 1f)
    max > 0.0 -> 0.5f
    else -> 1f
}

private fun formatMicrosDecimal(micros: Double): String =
    String.format(java.util.Locale.US, "%.6f", micros / 1_000_000.0)
