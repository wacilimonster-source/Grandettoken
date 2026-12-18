package com.wacil.grandettoken.sync

import com.wacil.grandettoken.sync.sync.DeviceRemoteStatus
import com.wacil.grandettoken.sync.sync.RemoteGrouping
import com.wacil.grandettoken.sync.sync.RemoteKindFilter
import com.wacil.grandettoken.sync.sync.RemoteLinkKind
import com.wacil.grandettoken.sync.sync.RemoteLinkSnapshot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteGroupingTest {
    private val srcHome = "a1b2c3d4e5f60718293a4b5c6d7e8f90"
    private val srcWork = "f9e8d7c6b5a4938271605f4e3d2c1b0a"

    private fun link(
        source: String,
        host: String,
        kind: RemoteLinkKind,
        enabled: Boolean = true,
        stale: Boolean = false,
        url: String = if (kind == RemoteLinkKind.Zcode) {
            "https://zcode.z.ai/remote/v4?sid=d_secret123&mid=11111111-2222-3333-4444-555555555555"
        } else {
            "https://accounts.google.com/AccountChooser?Email=alice%40example.com&continue=https%3A%2F%2Fantigravity.google.com%2Fr%2Faaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-v2"
        },
        accountHint: String = if (kind == RemoteLinkKind.Antigravity) "al***@example.com" else "",
    ) = RemoteLinkSnapshot(
        id = if (kind == RemoteLinkKind.Zcode) "zcode" else "antigravity",
        kind = kind,
        label = if (kind == RemoteLinkKind.Zcode) "ZCode" else "Antigravity",
        host = host,
        url = url,
        enabled = enabled,
        accountHint = accountHint,
        updatedAt = 1_796_560_000L,
        source = source,
        stale = stale,
    )

    @Test
    fun groupsTwoPcsBySourceAndOrdersToolsDeterministically() {
        val links = listOf(
            link(srcWork, "WORK-PC", RemoteLinkKind.Antigravity),
            link(srcHome, "HOME-PC", RemoteLinkKind.Antigravity),
            link(srcWork, "WORK-PC", RemoteLinkKind.Zcode),
            link(srcHome, "HOME-PC", RemoteLinkKind.Zcode),
        )

        val groups = RemoteGrouping.groupDevices(links)
        assertEquals(2, groups.size)
        assertEquals("HOME-PC", groups[0].displayTitle)
        assertEquals("WORK-PC", groups[1].displayTitle)
        assertEquals(listOf(RemoteLinkKind.Zcode, RemoteLinkKind.Antigravity), groups[0].entries.map { it.link.kind })
        assertEquals(listOf(RemoteLinkKind.Zcode, RemoteLinkKind.Antigravity), groups[1].entries.map { it.link.kind })
        assertEquals(DeviceRemoteStatus.Available, groups[0].status)
        assertEquals(2, groups[0].usableCount)
    }

    @Test
    fun sameSourceWithDifferentHostNamesStaysInOneGroup() {
        val links = listOf(
            link(srcWork, "PC", RemoteLinkKind.Zcode),
            link(srcWork, "OFFICE-LAPTOP", RemoteLinkKind.Antigravity),
        )

        val groups = RemoteGrouping.groupDevices(links)
        assertEquals(1, groups.size)
        assertEquals("OFFICE-LAPTOP", groups[0].host)
        assertEquals("OFFICE-LAPTOP", groups[0].displayTitle)
        assertEquals(2, groups[0].entries.size)
    }

    @Test
    fun duplicateHostNamesAcrossSourcesAreDisambiguatedEvenWhenFiltered() {
        val links = listOf(
            link(srcHome, "DESKTOP", RemoteLinkKind.Zcode),
            link(srcWork, "DESKTOP", RemoteLinkKind.Antigravity),
        )

        val all = RemoteGrouping.groupDevices(links)
        assertEquals(2, all.size)
        assertEquals("DESKTOP · #a1b2", all[0].displayTitle)
        assertEquals("DESKTOP · #f9e8", all[1].displayTitle)

        // 切到 ZCode 筛选时仍保持消歧后缀，不发生标题跳变
        val zcodeOnly = RemoteGrouping.groupDevices(links, filter = RemoteKindFilter.Zcode)
        assertEquals(1, zcodeOnly.size)
        assertEquals("DESKTOP · #a1b2", zcodeOnly[0].displayTitle)
    }

    @Test
    fun aliasPinAndUsabilityControlOrderingAndSubtitle() {
        val links = listOf(
            link(srcHome, "DESKTOP-AAA", RemoteLinkKind.Zcode, stale = true),
            link(srcWork, "DESKTOP-BBB", RemoteLinkKind.Zcode, enabled = true),
        )

        // 未置顶时可用设备排在陈旧设备前
        val unpinned = RemoteGrouping.groupDevices(links)
        assertEquals(srcWork, unpinned[0].groupKey)
        assertEquals(srcHome, unpinned[1].groupKey)
        assertEquals(DeviceRemoteStatus.Stale, unpinned[1].status)

        // 置顶 + 备注名生效，且原主机名保留在 subtitleHost
        val pinned = RemoteGrouping.groupDevices(
            links = links,
            aliases = mapOf(srcHome to "  家里台式机\n"),
            pinnedKeys = setOf(srcHome),
            failedSources = listOf("$srcHome:SYNC_NET"),
        )
        assertEquals(srcHome, pinned[0].groupKey)
        assertEquals("家里台式机", pinned[0].displayTitle)
        assertEquals("DESKTOP-AAA", pinned[0].subtitleHost)
        assertTrue(pinned[0].pinned)
        assertTrue(pinned[0].failed)
    }

    @Test
    fun statusAggregationAndUpdatedFlagAreScopedPerDevice() {
        val homeZcode = link(srcHome, "HOME-PC", RemoteLinkKind.Zcode, url = "https://zcode.z.ai/remote/v4?sid=new_home&mid=11111111")
        val homeAg = link(srcHome, "HOME-PC", RemoteLinkKind.Antigravity, enabled = false)
        val workAg = link(srcWork, "WORK-PC", RemoteLinkKind.Antigravity, enabled = false)

        val opened = mapOf(
            homeZcode.stableKey to RemoteGrouping.urlHash("https://zcode.z.ai/remote/v4?sid=old_home&mid=11111111"),
        )

        val groups = RemoteGrouping.groupDevices(
            links = listOf(homeZcode, homeAg, workAg),
            openedHashes = opened,
        )
        val home = groups.first { it.groupKey == srcHome }
        val work = groups.first { it.groupKey == srcWork }

        assertEquals(DeviceRemoteStatus.Partial, home.status)
        assertEquals(1, home.usableCount)
        assertEquals(2, home.totalCount)
        assertTrue(home.hasUpdatedLink)
        assertTrue(home.entries.first { it.link.kind == RemoteLinkKind.Zcode }.updated)
        assertFalse(home.entries.first { it.link.kind == RemoteLinkKind.Antigravity }.updated)

        assertEquals(DeviceRemoteStatus.Disabled, work.status)
        assertEquals(0, work.usableCount)
        assertFalse(work.hasUpdatedLink)
    }

    @Test
    fun filterHidesNonMatchingDevicesAndDisplaySummaryRedactsSecrets() {
        val zcode = link(srcHome, "HOME-PC", RemoteLinkKind.Zcode)
        val ag = link(srcWork, "WORK-PC", RemoteLinkKind.Antigravity)

        val onlyAg = RemoteGrouping.groupDevices(listOf(zcode, ag), filter = RemoteKindFilter.Antigravity)
        assertEquals(1, onlyAg.size)
        assertEquals(srcWork, onlyAg[0].groupKey)

        val zcodeSummary = RemoteGrouping.displaySummary(zcode.url)
        assertTrue(zcodeSummary.startsWith("zcode.z.ai · #"))
        assertFalse(zcodeSummary.contains("secret123"))
        assertFalse(zcodeSummary.contains("11111111"))

        val agSummary = RemoteGrouping.displaySummary(ag.url)
        assertTrue(agSummary.startsWith("accounts.google.com · #"))
        assertFalse(agSummary.contains("alice"))
        assertFalse(agSummary.contains("aaaaaaaa"))
    }
}
