package com.wacil.grandettoken.sync.sync

import java.net.URI

enum class RemoteKindFilter {
    All,
    Zcode,
    Antigravity,
}

enum class DeviceRemoteStatus {
    Available,
    Partial,
    Stale,
    Disabled,
}

data class RemoteEntryItem(
    val link: RemoteLinkSnapshot,
    val urlHash: String,
    val updated: Boolean,
    val summary: String,
) {
    val canUse: Boolean
        get() = !link.stale && link.enabled
}

data class DeviceRemoteGroup(
    val groupKey: String,
    val source: String,
    val host: String,
    val alias: String,
    val displayTitle: String,
    val subtitleHost: String,
    val disambiguator: String,
    val pinned: Boolean,
    val failed: Boolean,
    val status: DeviceRemoteStatus,
    val usableCount: Int,
    val totalCount: Int,
    val hasUpdatedLink: Boolean,
    val entries: List<RemoteEntryItem>,
)

object RemoteGrouping {
    const val MAX_ALIAS_CHARS = 32

    fun groupKeyOf(link: RemoteLinkSnapshot): String =
        link.source.trim().ifBlank { "host:${link.host.trim()}" }

    fun sanitizeAlias(raw: String): String =
        raw.filterNot { it.isISOControl() }.trim().take(MAX_ALIAS_CHARS)

    fun urlHash(url: String): String =
        SyncCrypto.hexEncode(SyncCrypto.sha256(url.toByteArray(Charsets.UTF_8))).take(16)

    /**
     * 脱敏摘要：仅展示域名 + URL 短哈希，绝不落屏明文 sid / mid / 邮箱参数。
     * 与桌面端 `remote_links::display_summary` 口径一致。
     */
    fun displaySummary(url: String): String {
        val host = try {
            URI(url).host?.lowercase()?.takeIf { it.isNotBlank() }
        } catch (_: Exception) {
            null
        } ?: "remote"
        return "$host · #${urlHash(url).take(8)}"
    }

    fun availableKinds(links: List<RemoteLinkSnapshot>): Set<RemoteLinkKind> =
        links.mapTo(LinkedHashSet()) { it.kind }

    fun matchesFilter(kind: RemoteLinkKind, filter: RemoteKindFilter): Boolean = when (filter) {
        RemoteKindFilter.All -> true
        RemoteKindFilter.Zcode -> kind == RemoteLinkKind.Zcode
        RemoteKindFilter.Antigravity -> kind == RemoteLinkKind.Antigravity
    }

    fun groupDevices(
        links: List<RemoteLinkSnapshot>,
        filter: RemoteKindFilter = RemoteKindFilter.All,
        aliases: Map<String, String> = emptyMap(),
        pinnedKeys: Set<String> = emptySet(),
        openedHashes: Map<String, String> = emptyMap(),
        failedSources: List<String> = emptyList(),
    ): List<DeviceRemoteGroup> {
        if (links.isEmpty()) return emptyList()

        val failedSourceSet = failedSources.mapTo(HashSet()) { it.substringBefore(':') }
        val byKey = LinkedHashMap<String, MutableList<RemoteLinkSnapshot>>()
        for (link in links) {
            byKey.getOrPut(groupKeyOf(link)) { mutableListOf() }.add(link)
        }

        // 先基于全量设备解析名称并做同名消歧，避免切换工具筛选时设备标题跳变。
        data class DeviceMeta(
            val groupKey: String,
            val source: String,
            val host: String,
            val alias: String,
            val baseName: String,
        )

        val metas = byKey.map { (key, allDeviceLinks) ->
            val source = allDeviceLinks.firstOrNull { it.source.isNotBlank() }?.source.orEmpty()
            val host = pickBestHost(allDeviceLinks)
            val alias = aliases[key]?.let(::sanitizeAlias).orEmpty()
            val baseName = alias.ifBlank { host }
            DeviceMeta(
                groupKey = key,
                source = source,
                host = host,
                alias = alias,
                baseName = baseName,
            )
        }
        val nameCounts = metas.groupingBy { it.baseName.lowercase() }.eachCount()

        val groups = mutableListOf<DeviceRemoteGroup>()
        for (meta in metas) {
            val rawLinks = byKey[meta.groupKey].orEmpty()
            val filtered = rawLinks
                .filter { matchesFilter(it.kind, filter) }
                .sortedWith(
                    compareBy<RemoteLinkSnapshot> { it.kind.ordinal }
                        .thenBy { it.id }
                        .thenBy { it.label }
                )
            if (filtered.isEmpty()) continue

            val entries = filtered.map { link ->
                val hash = urlHash(link.url)
                val prev = openedHashes[link.stableKey]
                RemoteEntryItem(
                    link = link,
                    urlHash = hash,
                    updated = prev != null && prev != hash,
                    summary = displaySummary(link.url),
                )
            }

            val usableCount = entries.count { it.canUse }
            val status = when {
                entries.all { it.link.stale } -> DeviceRemoteStatus.Stale
                usableCount == entries.size -> DeviceRemoteStatus.Available
                usableCount > 0 -> DeviceRemoteStatus.Partial
                else -> DeviceRemoteStatus.Disabled
            }

            val duplicate = (nameCounts[meta.baseName.lowercase()] ?: 0) > 1
            val disambiguator = if (duplicate) {
                val shortId = meta.source.take(4).ifBlank { urlHash(meta.groupKey).take(4) }
                "#$shortId"
            } else {
                ""
            }
            val displayTitle = if (disambiguator.isEmpty()) {
                meta.baseName
            } else {
                "${meta.baseName} · $disambiguator"
            }
            val subtitleHost = if (meta.alias.isNotBlank() && !meta.alias.equals(meta.host, ignoreCase = true)) {
                meta.host
            } else {
                ""
            }

            groups.add(
                DeviceRemoteGroup(
                    groupKey = meta.groupKey,
                    source = meta.source,
                    host = meta.host,
                    alias = meta.alias,
                    displayTitle = displayTitle,
                    subtitleHost = subtitleHost,
                    disambiguator = disambiguator,
                    pinned = meta.groupKey in pinnedKeys,
                    failed = meta.source.isNotBlank() && meta.source in failedSourceSet,
                    status = status,
                    usableCount = usableCount,
                    totalCount = entries.size,
                    hasUpdatedLink = entries.any { it.updated },
                    entries = entries,
                )
            )
        }

        return groups.sortedWith(
            compareByDescending<DeviceRemoteGroup> { it.pinned }
                .thenByDescending { it.usableCount > 0 }
                .thenBy { it.displayTitle.lowercase() }
                .thenBy { it.groupKey }
        )
    }

    private fun pickBestHost(links: List<RemoteLinkSnapshot>): String {
        val candidates = links.map { it.host.trim() }.filter { it.isNotBlank() }
        return candidates.firstOrNull { !it.equals("PC", ignoreCase = true) }
            ?: candidates.firstOrNull()
            ?: "未命名设备"
    }
}
