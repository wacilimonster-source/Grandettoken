package com.wacil.grandettoken.sync.sync

import java.net.URI
import java.net.URLDecoder

/**
 * 跨来源合并：按 platformId 取最新整条记录，不跨来源拼接、不求和。
 * 与 contract/README.md 第 6 节一致。
 */
object SyncMerge {
    private val platformPattern = Regex("^[A-Za-z0-9][A-Za-z0-9._:-]{0,63}$")
    private const val MAX_REMOTE_LINKS = 16
    private const val MAX_REMOTE_URL_CHARS = 1024

    fun isValidRemoteUrl(kind: RemoteLinkKind, raw: String): Boolean {
        if (raw.isEmpty() || raw.length > MAX_REMOTE_URL_CHARS) return false
        if (raw.any { it.isISOControl() || it.isWhitespace() }) return false
        val uri = try {
            URI(raw)
        } catch (_: Exception) {
            return false
        }
        if (uri.scheme?.lowercase() != "https") return false
        if (!uri.rawUserInfo.isNullOrEmpty()) return false
        val host = uri.host?.lowercase() ?: return false
        val path = uri.rawPath.orEmpty()
        return when (kind) {
            RemoteLinkKind.Zcode -> host == "zcode.z.ai" && path.startsWith("/remote")
            RemoteLinkKind.Antigravity -> when {
                host == "antigravity.google.com" -> path == "/" || path.startsWith("/r/")
                host == "accounts.google.com" && path == "/AccountChooser" -> {
                    val cont = extractQueryParam(uri.rawQuery, "continue") ?: return false
                    if (!isValidRemoteUrl(RemoteLinkKind.Antigravity, cont)) return false
                    val innerHost = try {
                        URI(cont).host?.lowercase()
                    } catch (_: Exception) {
                        null
                    }
                    innerHost == "antigravity.google.com"
                }
                else -> false
            }
            RemoteLinkKind.Unknown -> false
        }
    }

    private fun extractQueryParam(rawQuery: String?, key: String): String? {
        if (rawQuery.isNullOrEmpty()) return null
        for (pair in rawQuery.split('&')) {
            val idx = pair.indexOf('=')
            if (idx <= 0) continue
            val k = pair.substring(0, idx)
            if (k == key) {
                return try {
                    URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
                } catch (_: Exception) {
                    null
                }
            }
        }
        return null
    }

    fun validate(snap: SyncSnapshot): Boolean {
        if (snap.v != 1) return false
        if (!SyncCrypto.validSource(snap.source)) return false
        if (snap.seq <= 0 || snap.at <= 0) return false
        if (snap.app.length > 40) return false
        if (snap.channels.size > 64) return false
        for (ch in snap.channels) {
            if (!platformPattern.matches(ch.platformId)) return false
            if (ch.id.isEmpty() || ch.id.length > 64) return false
            if (ch.name.isBlank() || ch.name.length > 40) return false
            if (ch.unit.isBlank() || ch.unit.length > 16 || ch.unit.any { it == '|' }) return false
            if (ch.updatedAt <= 0) return false
            if (ch.windows.size > 16 || ch.expiring.size > 64 || ch.history.size > 7) return false
            if (!Decimal.valid(ch.remaining) && ch.remaining != null) return false
            if (!Decimal.valid(ch.total) && ch.total != null) return false
            if (!Decimal.valid(ch.percent) && ch.percent != null) return false
            if (!Decimal.valid(ch.day) && ch.day != null) return false
            if (!Decimal.valid(ch.week) && ch.week != null) return false
            if (!Decimal.valid(ch.month) && ch.month != null) return false
            for (w in ch.windows) {
                if (w.label.length > 40) return false
                if (w.remainPercent != null && !Decimal.valid(w.remainPercent)) return false
            }
            for (e in ch.expiring) {
                if (!Decimal.valid(e.amount) || e.at <= 0) return false
            }
            for (h in ch.history) {
                if (h.periodEnd <= h.periodStart || h.revisedAt < 0) return false
                if (h.balance != null && !Decimal.valid(h.balance)) return false
                if (h.spent != null && !Decimal.valid(h.spent)) return false
            }
        }
        snap.checkin?.let { ck ->
            if (ck.items.size > 64) return false
            if (ck.done > ck.total || ck.total > ck.items.size) return false
            if (ck.items.any { it.itemId.isEmpty() || it.observedAt <= 0 }) return false
        }
        if (snap.remoteLinks.size > MAX_REMOTE_LINKS) return false
        // 单条坏链接在 mergeRemoteLinks 逐条跳过，不再整源 PAYLOAD_INVALID 拖垮渠道/签到/历史（R1-P2-14）。
        return true
    }

    private fun isValidRemoteLink(link: RemoteLinkSnapshot): Boolean {
        if (!platformPattern.matches(link.id)) return false
        if (link.label.isBlank() || link.label.length > 40) return false
        if (link.host.isBlank() || link.host.length > 40) return false
        if (link.accountHint.length > 64) return false
        if (link.updatedAt <= 0) return false
        return isValidRemoteUrl(link.kind, link.url)
    }

    fun merge(
        snapshots: List<SyncSnapshot>,
        failedSources: List<String> = emptyList(),
    ): MergedSnapshot {
        val failed = failedSources.toMutableList()
        val bySource = LinkedHashMap<String, SyncSnapshot>()
        for (snap in snapshots) {
            if (!validate(snap)) {
                failed.add("${snap.source}:${SyncCodes.PAYLOAD_INVALID}")
                continue
            }
            val old = bySource[snap.source]
            if (old == null) {
                bySource[snap.source] = snap
            } else if (snap.seq > old.seq) {
                bySource[snap.source] = snap
            } else if (snap.seq == old.seq && snap != old) {
                failed.add("${snap.source}:${SyncCodes.CONFLICT}")
            }
        }

        val picked = LinkedHashMap<String, Pair<String, ChannelSnapshot>>()
        for (snap in bySource.values) {
            for (ch in snap.channels) {
                val cur = picked[ch.platformId]
                val wins = cur == null ||
                    ch.updatedAt > cur.second.updatedAt ||
                    (ch.updatedAt == cur.second.updatedAt && (
                        (!ch.stale && cur.second.stale) ||
                            (ch.stale == cur.second.stale && snap.source < cur.first)
                    ))
                if (wins) {
                    picked[ch.platformId] = snap.source to ch
                }
            }
        }

        val history = LinkedHashMap<HistKey, HistPick>()
        for (snap in bySource.values) {
            for (ch in snap.channels) {
                for (point in ch.history) {
                    val key = HistKey(ch.platformId, point.periodStart, point.periodEnd, point.unit)
                    val cur = history[key]
                    if (cur == null ||
                        point.revisedAt > cur.revisedAt ||
                        (point.revisedAt == cur.revisedAt && snap.source < cur.source)
                    ) {
                        history[key] = HistPick(point.revisedAt, snap.source, point)
                    }
                }
            }
        }

        val channels = picked.entries.sortedBy { it.key }.map { (platformId, pair) ->
            val hist = history.entries
                .filter { it.key.platformId == platformId }
                .map { it.value.point }
                .sortedBy { it.periodStart }
                .takeLast(7)
            pair.second.copy(history = hist)
        }

        val checkin = mergeCheckin(bySource.values)
        val totals = recomputeTotals(channels)
        val remoteLinks = mergeRemoteLinks(bySource.values)
        return MergedSnapshot(
            channels = channels,
            checkin = checkin,
            totals = totals,
            remoteLinks = remoteLinks,
            sources = bySource.size,
            failedSources = failed.distinct(),
            generatedAt = bySource.values.maxOfOrNull { it.at } ?: 0,
            staleChannels = channels.count { it.stale },
        )
    }

    private fun mergeRemoteLinks(snapshots: Collection<SyncSnapshot>): List<RemoteLinkSnapshot> {
        val picked = LinkedHashMap<Pair<String, String>, RemoteLinkSnapshot>()
        for (snap in snapshots) {
            for (link in snap.remoteLinks) {
                if (!isValidRemoteLink(link)) continue
                picked[snap.source to link.id] = link.copy(source = snap.source, stale = false)
            }
        }
        return picked.values.sortedWith(
            compareBy<RemoteLinkSnapshot> { it.kind.ordinal }
                .thenBy { it.host }
                .thenBy { it.id }
                .thenBy { it.source }
        )
    }

    /**
     * 部分来源失败/被水位跳过时，仅保留对应失败来源的旧渠道与旧链接并标 stale，
     * 避免把健康来源已撤销的链接或渠道错误复活（R1-P2-15）。
     */
    fun retainMissing(
        next: MergedSnapshot,
        previous: MergedSnapshot?,
        failedSources: Set<String> = emptySet(),
    ): MergedSnapshot {
        if (previous == null) return next
        val failedIds = if (failedSources.isNotEmpty()) {
            failedSources
        } else {
            next.failedSources.mapTo(HashSet()) { it.substringBefore(':') }
        }
        if (failedIds.isEmpty()) return next
        val present = next.channels.mapTo(HashSet()) { it.platformId }
        val missing = previous.channels
            .filterNot { it.platformId in present }
            .map { it.copy(stale = true) }
        val channels = if (missing.isEmpty()) next.channels else (next.channels + missing).sortedBy { it.platformId }

        val presentLinks = next.remoteLinks.mapTo(HashSet()) { it.stableKey }
        val missingLinks = previous.remoteLinks
            .filter { it.source in failedIds && it.stableKey !in presentLinks }
            .map { it.copy(stale = true) }
        val remoteLinks = if (missingLinks.isEmpty()) {
            next.remoteLinks
        } else {
            (next.remoteLinks + missingLinks).sortedWith(
                compareBy<RemoteLinkSnapshot> { it.kind.ordinal }
                    .thenBy { it.host }
                    .thenBy { it.id }
                    .thenBy { it.source }
            )
        }
        if (missing.isEmpty() && missingLinks.isEmpty()) return next
        return next.copy(
            channels = channels,
            totals = recomputeTotals(channels),
            remoteLinks = remoteLinks,
            staleChannels = channels.count { it.stale },
        )
    }

    private fun mergeCheckin(snapshots: Collection<SyncSnapshot>): CheckinSnapshot? {
        val date = snapshots.mapNotNull { it.checkin?.date }.maxOrNull() ?: return null
        val items = LinkedHashMap<String, Pair<Long, Pair<String, CheckinItem>>>()
        for (snap in snapshots) {
            val ck = snap.checkin ?: continue
            if (ck.date != date) continue
            for (item in ck.items) {
                val cur = items[item.itemId]
                if (cur == null ||
                    item.observedAt > cur.first ||
                    (item.observedAt == cur.first && snap.source < cur.second.first)
                ) {
                    items[item.itemId] = item.observedAt to (snap.source to item)
                }
            }
        }
        if (items.isEmpty()) return null
        val merged = items.values.map { it.second.second }.sortedBy { it.itemId }
        val done = merged.count { it.status == CheckinStatus.Done }
        val pending = merged.count { it.status == CheckinStatus.Pending }
        val unsupported = merged.count { it.status == CheckinStatus.Unsupported }
        val unknown = merged.count { it.status == CheckinStatus.Unknown }
        return CheckinSnapshot(
            date = date,
            timeZone = "Asia/Shanghai",
            items = merged,
            done = done,
            total = done + pending,
            unsupported = unsupported,
            unknown = unknown,
        )
    }

    private fun recomputeTotals(channels: List<ChannelSnapshot>): TotalsSnapshot {
        val money = channels.filter { it.kind == ChannelKind.Money }
        val cny = Decimal.sum(money.filter { it.unit == "CNY" }.map { it.remaining })
        val today = Decimal.sum(money.filter { it.unit == "CNY" }.map { it.day })
        val others = money
            .filter { it.unit != "CNY" }
            .groupBy { it.unit }
            .mapNotNull { (unit, list) ->
                Decimal.sum(list.map { it.remaining })?.let { OtherMoney(unit, it) }
            }
            .sortedBy { it.unit }
        return TotalsSnapshot(cny = cny, others = others, today = today)
    }

    private data class HistKey(
        val platformId: String,
        val periodStart: Long,
        val periodEnd: Long,
        val unit: String,
    )

    private data class HistPick(
        val revisedAt: Long,
        val source: String,
        val point: HistoryPoint,
    )
}
