package com.wacil.grandettoken.sync

import com.wacil.grandettoken.sync.sync.RemoteLinkKind
import com.wacil.grandettoken.sync.sync.RemoteLinkSnapshot
import com.wacil.grandettoken.sync.sync.SyncMerge
import com.wacil.grandettoken.sync.sync.SyncSnapshot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteLinksMergeTest {
    private val srcA = "s_0123456789abcdef0123456789abcdef"
    private val srcB = "s_0123456789abcdef0123456789abcdee"

    private fun zcodeLink(url: String = "https://zcode.z.ai/remote/v4?sid=d_abc123456&mid=11111111-2222-3333-4444-555555555555") =
        RemoteLinkSnapshot(
            id = "zcode",
            kind = RemoteLinkKind.Zcode,
            label = "ZCode",
            host = "PC-A",
            url = url,
            enabled = true,
            updatedAt = 1_796_560_000L,
        )

    private fun agLink(url: String = "https://accounts.google.com/AccountChooser?Email=a%40b.com&continue=https%3A%2F%2Fantigravity.google.com%2Fr%2Faaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-v2") =
        RemoteLinkSnapshot(
            id = "antigravity",
            kind = RemoteLinkKind.Antigravity,
            label = "Antigravity",
            host = "PC-A",
            url = url,
            enabled = true,
            accountHint = "a***@b.com",
            updatedAt = 1_796_560_000L,
        )

    @Test
    fun validatesAllowedUrlsAndRejectsUntrustedOnes() {
        assertTrue(SyncMerge.isValidRemoteUrl(RemoteLinkKind.Zcode, zcodeLink().url))
        assertTrue(SyncMerge.isValidRemoteUrl(RemoteLinkKind.Antigravity, agLink().url))
        assertTrue(
            SyncMerge.isValidRemoteUrl(
                RemoteLinkKind.Antigravity,
                "https://antigravity.google.com/r/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-v2",
            )
        )

        assertFalse(SyncMerge.isValidRemoteUrl(RemoteLinkKind.Zcode, "http://zcode.z.ai/remote/v4?sid=1"))
        assertFalse(SyncMerge.isValidRemoteUrl(RemoteLinkKind.Zcode, "https://evil.example/remote/v4"))
        assertFalse(
            SyncMerge.isValidRemoteUrl(
                RemoteLinkKind.Antigravity,
                "https://accounts.google.com/AccountChooser?Email=a%40b.com&continue=https%3A%2F%2Fevil.example%2Fr%2F1",
            )
        )
        assertFalse(SyncMerge.isValidRemoteUrl(RemoteLinkKind.Antigravity, "javascript:alert(1)"))
    }

    @Test
    fun mergesRemoteLinksPerSourceAndRetainsMissingAsStale() {
        val snapA = SyncSnapshot(
            v = 1,
            source = srcA,
            seq = 1,
            at = 1_796_560_000L,
            app = "0.4.1",
            remoteLinks = listOf(agLink()),
        )
        val snapB = SyncSnapshot(
            v = 1,
            source = srcB,
            seq = 1,
            at = 1_796_560_010L,
            app = "0.4.1",
            remoteLinks = listOf(zcodeLink()),
        )
        val merged = SyncMerge.merge(listOf(snapA, snapB))
        assertEquals(2, merged.remoteLinks.size)
        assertEquals(RemoteLinkKind.Zcode, merged.remoteLinks[0].kind)
        assertEquals(srcB, merged.remoteLinks[0].source)
        assertEquals(RemoteLinkKind.Antigravity, merged.remoteLinks[1].kind)
        assertEquals(srcA, merged.remoteLinks[1].source)

        // 模拟本轮 srcB 失败时 retainMissing 仅保留失败来源的旧链接并标 stale（R1-P2-15）
        val partial = SyncMerge.merge(listOf(snapA), listOf("$srcB:DECRYPT_FAILED"))
        val retained = SyncMerge.retainMissing(partial, merged, setOf(srcB))
        assertEquals(2, retained.remoteLinks.size)
        val retainedZcode = retained.remoteLinks.first { it.kind == RemoteLinkKind.Zcode }
        assertTrue(retainedZcode.stale)

        // 若 srcB 未失败（主动撤销），则不得被复活
        val revoked = SyncMerge.retainMissing(SyncMerge.merge(listOf(snapA)), merged, emptySet())
        assertEquals(1, revoked.remoteLinks.size)
    }

    @Test
    fun skipsInvalidRemoteLinkWithoutDroppingWholeSource() {
        val bad = SyncSnapshot(
            v = 1,
            source = srcA,
            seq = 1,
            at = 1_796_560_000L,
            app = "0.4.1",
            remoteLinks = listOf(zcodeLink("https://evil.example/remote/v4")),
        )
        assertTrue(SyncMerge.validate(bad))
        val merged = SyncMerge.merge(listOf(bad))
        assertTrue(merged.remoteLinks.isEmpty())
    }

    @Test
    fun decodesUnknownRemoteLinkKindWithoutDroppingWholeSource() {
        val raw = """
            {
              "v": 1,
              "source": "$srcA",
              "seq": 2,
              "at": 1796560000,
              "app": "0.4.6",
              "remoteLinks": [
                {
                  "id": "future-tool",
                  "kind": "future_kind",
                  "label": "Future",
                  "host": "PC-A",
                  "url": "https://example.com/r/1",
                  "enabled": true,
                  "updatedAt": 1796560000
                },
                {
                  "id": "zcode",
                  "kind": "zcode",
                  "label": "ZCode",
                  "host": "PC-A",
                  "url": "https://zcode.z.ai/remote/v4?sid=d_abc123456&mid=11111111-2222-3333-4444-555555555555",
                  "enabled": true,
                  "updatedAt": 1796560000
                }
              ]
            }
        """.trimIndent()
        val snap = com.wacil.grandettoken.sync.sync.SyncJson.decodeFromString(
            SyncSnapshot.serializer(),
            raw,
        )
        assertTrue(SyncMerge.validate(snap))
        val merged = SyncMerge.merge(listOf(snap))
        assertEquals(1, merged.remoteLinks.size)
        assertEquals(RemoteLinkKind.Zcode, merged.remoteLinks[0].kind)
    }
}
