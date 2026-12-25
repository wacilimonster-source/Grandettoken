package com.wacil.grandettoken.sync

import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.ExpiringSnapshot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneOffset
import java.time.ZonedDateTime

class SemanticDateTest {
    private val zone = ZoneOffset.ofHours(8)

    private fun ts(y: Int, m: Int, d: Int, h: Int = 12): Long =
        ZonedDateTime.of(y, m, d, h, 0, 0, 0, zone).toEpochSecond()

    @Test
    fun `semantic date prioritizes today tomorrow day-after and Monday-based weeks`() {
        // 2026-12-21 is Monday
        val now = ts(2026, 12, 21, 10)
        assertEquals("今天", SemanticDate.label(ts(2026, 12, 21, 23), now, zone))
        assertEquals("明天", SemanticDate.label(ts(2026, 12, 22, 9), now, zone))
        assertEquals("后天", SemanticDate.label(ts(2026, 12, 23, 9), now, zone))
        assertEquals("本周四", SemanticDate.label(ts(2026, 12, 24, 9), now, zone))
        assertEquals("本周日", SemanticDate.label(ts(2026, 12, 27, 9), now, zone))
        assertEquals("下周一", SemanticDate.label(ts(2026, 12, 28, 9), now, zone))
        assertEquals("2027-01-10 周日", SemanticDate.label(ts(2027, 1, 10, 9), now, zone))
    }

    @Test
    fun `expiry summary includes 7 calendar days and excludes stale or 8th-day entries`() {
        val now = ts(2026, 12, 21, 10)
        val freshPts = ChannelSnapshot(
            platformId = "trae",
            id = "trae",
            name = "Trae",
            kind = ChannelKind.Points,
            unit = "credits",
            remaining = "500",
            updatedAt = now - 60,
            expiring = listOf(
                ExpiringSnapshot(amount = "120", at = ts(2026, 12, 23, 8)),
                // 第 8 天零点：必须排除（AGENTS §8.9）
                ExpiringSnapshot(amount = "300", at = ts(2026, 12, 28, 0)),
            ),
        )
        val stalePts = ChannelSnapshot(
            platformId = "workbuddy",
            id = "workbuddy",
            name = "WorkBuddy",
            kind = ChannelKind.Points,
            unit = "credits",
            remaining = "200",
            stale = true,
            updatedAt = now - 60,
            expiring = listOf(ExpiringSnapshot(amount = "80", at = ts(2026, 12, 22, 8))),
        )
        val summary = SemanticDate.expirySummary(listOf(freshPts, stalePts), now, zone)
        assertTrue(summary.hasConfirmed)
        assertEquals(1, summary.channelCount)
        assertEquals(setOf("trae"), summary.channelIds)
        assertEquals(120_000_000L, summary.totalMicros)
        assertEquals("120 分", summary.formattedTotal())

        val empty = SemanticDate.expirySummary(listOf(stalePts), now, zone)
        assertFalse(empty.hasConfirmed)
    }
}
