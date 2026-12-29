package com.wacil.grandettoken.sync

import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelOrdering
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.ExpiringSnapshot
import java.io.File
import java.time.Instant
import java.time.ZoneOffset
import javax.xml.parsers.DocumentBuilderFactory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class UxWave4Test {
    private fun ch(
        id: String = "demo",
        kind: ChannelKind = ChannelKind.Money,
        unit: String = "CNY",
        remaining: String? = "50",
        percent: String? = null,
        updatedAt: Long = 10_000L,
        stale: Boolean = false,
        errorCode: String? = null,
        expiring: List<ExpiringSnapshot> = emptyList(),
    ) = ChannelSnapshot(
        platformId = id,
        id = id,
        name = id,
        kind = kind,
        unit = unit,
        remaining = remaining,
        percent = percent,
        updatedAt = updatedAt,
        stale = stale,
        errorCode = errorCode,
        expiring = expiring,
    )

    @Test
    fun needsAttention_aligns_with_freshness_and_low_balance_rules() {
        val now = 20_000L
        assertFalse(ChannelOrdering.needsAttention(ch(remaining = "10.01", updatedAt = now - 60), now))
        assertTrue(ChannelOrdering.needsAttention(ch(remaining = "10", updatedAt = now - 60), now))
        assertTrue(ChannelOrdering.needsAttention(ch(remaining = "5.5", updatedAt = now - 60), now))
        // 非人民币金额不套用 ¥10 阈值
        assertFalse(ChannelOrdering.needsAttention(ch(unit = "USD", remaining = "5", updatedAt = now - 60), now))
        // 超过 2 小时未更新即使 stale=false 也应进入需要关注
        assertTrue(ChannelOrdering.needsAttention(ch(remaining = "999", updatedAt = now - 7_201), now))
        // 配额阈值 20%
        assertTrue(ChannelOrdering.needsAttention(ch(kind = ChannelKind.Quota, unit = "%", percent = "20", updatedAt = now - 60), now))
        assertFalse(ChannelOrdering.needsAttention(ch(kind = ChannelKind.Quota, unit = "%", percent = "25", updatedAt = now - 60), now))
    }

    @Test
    fun formatExpiryTag_never_labels_past_only_entries_as_upcoming() {
        val now = 1_800_000_000L
        assertNull(formatExpiryTag(ch(kind = ChannelKind.Points, expiring = emptyList()), now))
        val pastOnly = ch(
            kind = ChannelKind.Points,
            expiring = listOf(ExpiringSnapshot(at = now - 3600, amount = "100")),
        )
        assertEquals("已过期", formatExpiryTag(pastOnly, now))

        val mixed = ch(
            kind = ChannelKind.Points,
            expiring = listOf(
                ExpiringSnapshot(at = now - 3600, amount = "100"),
                ExpiringSnapshot(at = now + 86_400, amount = "200"),
            ),
        )
        val tag = formatExpiryTag(mixed, now)
        assertTrue(tag != null && tag.endsWith("到期"), "expected upcoming expiry tag, got $tag")
    }

    @Test
    fun formatQuotaResetText_distinguishes_past_and_future_iso() {
        val now = 1_800_000_000L
        val pastIso = Instant.ofEpochSecond(now - 60).atOffset(ZoneOffset.UTC).toString()
        val futureIso = Instant.ofEpochSecond(now + 7200).atOffset(ZoneOffset.UTC).toString()
        assertEquals("待刷新", formatQuotaResetText(pastIso, now))
        assertTrue(formatQuotaResetText(futureIso, now).endsWith("重置"))
        assertEquals("每周一重置", formatQuotaResetText("每周一重置", now))
    }

    @Test
    fun normalizeSeriesY_centers_constant_nonzero_balance_and_grounds_zero() {
        assertEquals(0f, normalizeSeriesY(100.0, 20.0, 100.0))
        assertEquals(1f, normalizeSeriesY(20.0, 20.0, 100.0))
        assertEquals(0.5f, normalizeSeriesY(60.0, 20.0, 100.0))
        // 常值非零居中绘制，避免视觉贴底误读为零
        assertEquals(0.5f, normalizeSeriesY(50.0, 50.0, 50.0))
        // 全零贴底线
        assertEquals(1f, normalizeSeriesY(0.0, 0.0, 0.0))
    }

    @Test
    fun formatPublishedAt_strips_raw_iso_markers() {
        assertEquals("—", formatPublishedAt(""))
        val formatted = formatPublishedAt("2026-12-28T08:30:00Z")
        assertFalse(formatted.contains('T'))
        assertFalse(formatted.contains('Z'))
        assertTrue(formatted.contains("2026-12-"))
    }

    /** P0-1 回归：Android TextView uniform autoSize 要求 max > min，否则 RemoteViews inflate 抛 IllegalArgumentException。 */
    @Test
    fun widget_layouts_autosize_strictly_have_max_greater_than_min() {
        val layoutDir = listOf(
            File("src/main/res/layout"),
            File("app/src/main/res/layout"),
        ).firstOrNull { it.isDirectory }
            ?: error("cannot locate res/layout directory from ${File(".").absolutePath}")

        val files = listOf("widget_strip.xml", "widget_card.xml").map { File(layoutDir, it) }
        val factory = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
        val androidNs = "http://schemas.android.com/apk/res/android"

        files.forEach { file ->
            assertTrue(file.isFile, "missing layout ${file.path}")
            val doc = factory.newDocumentBuilder().parse(file)
            val nodes = doc.getElementsByTagName("TextView")
            for (i in 0 until nodes.length) {
                val el = nodes.item(i) as org.w3c.dom.Element
                val autoType = el.getAttributeNS(androidNs, "autoSizeTextType")
                if (autoType == "uniform") {
                    val id = el.getAttributeNS(androidNs, "id")
                    val minRaw = el.getAttributeNS(androidNs, "autoSizeMinTextSize")
                    val maxRaw = el.getAttributeNS(androidNs, "autoSizeMaxTextSize")
                    val minSp = minRaw.removeSuffix("sp").toDoubleOrNull()
                        ?: error("${file.name} $id invalid autoSizeMinTextSize=$minRaw")
                    val maxSp = maxRaw.removeSuffix("sp").toDoubleOrNull()
                        ?: error("${file.name} $id invalid autoSizeMaxTextSize=$maxRaw")
                    assertTrue(
                        maxSp > minSp,
                        "${file.name} $id: autoSizeMaxTextSize ($maxRaw) must be strictly > autoSizeMinTextSize ($minRaw)",
                    )
                }
            }
        }
    }
}
