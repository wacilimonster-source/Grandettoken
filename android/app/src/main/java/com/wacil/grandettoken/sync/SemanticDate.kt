package com.wacil.grandettoken.sync

import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.Decimal
import java.time.DayOfWeek
import java.time.Instant
import java.time.ZoneId
import java.time.temporal.ChronoUnit

internal data class ExpirySummary(
    val totalMicros: Long,
    val channelIds: Set<String>,
) {
    val hasConfirmed: Boolean
        get() = totalMicros > 0L && channelIds.isNotEmpty()

    val channelCount: Int
        get() = channelIds.size

    fun formattedTotal(): String = Decimal.display(formatMicros(totalMicros), "credits", points = true)
}

/**
 * 与 PC 端 `ui/fmt.rs::date_label` 对齐的语义日期：
 * 优先「今天 / 明天 / 后天」，其余按周一开始的自然周显示「本周X / 下周X / [YYYY-]MM-dd 周X」。
 */
internal object SemanticDate {
    fun label(tsSeconds: Long, nowSeconds: Long, zone: ZoneId = ZoneId.systemDefault()): String {
        if (tsSeconds <= 0L) return "日期未知"
        val target = Instant.ofEpochSecond(tsSeconds).atZone(zone).toLocalDate()
        val today = Instant.ofEpochSecond(nowSeconds).atZone(zone).toLocalDate()
        return when (ChronoUnit.DAYS.between(today, target)) {
            0L -> "今天"
            1L -> "明天"
            2L -> "后天"
            else -> {
                val targetMonday = target.minusDays((target.dayOfWeek.value - 1).toLong())
                val todayMonday = today.minusDays((today.dayOfWeek.value - 1).toLong())
                val weeks = ChronoUnit.DAYS.between(todayMonday, targetMonday) / 7L
                val wd = weekdayZh(target.dayOfWeek)
                when (weeks) {
                    0L -> "本周$wd"
                    1L -> "下周$wd"
                    else -> {
                        val yearPrefix = if (target.year == today.year) "" else "${target.year}-"
                        val mm = target.monthValue.toString().padStart(2, '0')
                        val dd = target.dayOfMonth.toString().padStart(2, '0')
                        "$yearPrefix$mm-$dd 周$wd"
                    }
                }
            }
        }
    }

    /** 今天起 7 个本地自然日内的已确认临期积分（排除陈旧/失败渠道，与 PC 端同口径）。 */
    fun expirySummary(
        channels: List<ChannelSnapshot>,
        nowSeconds: Long,
        zone: ZoneId = ZoneId.systemDefault(),
    ): ExpirySummary {
        val todayStart = Instant.ofEpochSecond(nowSeconds).atZone(zone).toLocalDate()
        val windowEnd = todayStart.plusDays(7).atStartOfDay(zone).toEpochSecond()
        var total = 0L
        val ids = LinkedHashSet<String>()
        for (ch in channels) {
            if (ch.kind != ChannelKind.Points) continue
            if (ChannelFreshness.state(ch, nowSeconds) != ChannelFreshness.State.Fresh) continue
            var chSum = 0L
            for (exp in ch.expiring) {
                if (exp.at <= nowSeconds || exp.at >= windowEnd) continue
                val micros = Decimal.parseMicros(exp.amount) ?: continue
                if (micros > 0L) chSum += micros
            }
            if (chSum > 0L) {
                total += chSum
                ids.add(ch.platformId)
            }
        }
        return ExpirySummary(totalMicros = total, channelIds = ids)
    }

    private fun weekdayZh(day: DayOfWeek): String = when (day) {
        DayOfWeek.MONDAY -> "一"
        DayOfWeek.TUESDAY -> "二"
        DayOfWeek.WEDNESDAY -> "三"
        DayOfWeek.THURSDAY -> "四"
        DayOfWeek.FRIDAY -> "五"
        DayOfWeek.SATURDAY -> "六"
        DayOfWeek.SUNDAY -> "日"
    }
}

private fun formatMicros(micros: Long): String {
    val intPart = micros / 1_000_000L
    val frac = (micros % 1_000_000L).toString().padStart(6, '0').trimEnd('0')
    return if (frac.isEmpty()) intPart.toString() else "$intPart.$frac"
}
