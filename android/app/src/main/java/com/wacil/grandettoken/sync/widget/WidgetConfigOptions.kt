package com.wacil.grandettoken.sync.widget

import com.wacil.grandettoken.sync.sync.ChannelKind
import com.wacil.grandettoken.sync.sync.ChannelSnapshot
import com.wacil.grandettoken.sync.sync.MergedSnapshot
import com.wacil.grandettoken.sync.sync.WindowSnapshot

internal data class WidgetOption(
    val entry: WidgetEntry,
    val channel: ChannelSnapshot?,
    val valueText: String,
    val available: Boolean,
    val preferred: Boolean,
)

internal fun buildOptions(
    cache: MergedSnapshot?,
    saved: List<WidgetEntry>,
): List<WidgetOption> {
    val result = mutableListOf<WidgetOption>()
    cache?.channels.orEmpty().forEach { channel ->
        when {
            channel.kind == ChannelKind.Quota &&
                (channel.platformId == "codex" || channel.platformId.substringBefore(':') == "antigravity") &&
                channel.windows.any { it.key.isNotBlank() } -> {
                val sorted = channel.windows
                    .filter { it.key.isNotBlank() }
                    .sortedWith(compareBy(::windowOrder).thenBy { it.key })
                val weeklyKey = sorted.firstOrNull { it.main }?.key
                    ?: sorted.firstOrNull { it.key == "weekly" || it.key == "gemini-weekly" }?.key
                    ?: sorted.first().key
                sorted.forEach { window ->
                    val entry = WidgetEntry(
                        platformId = channel.platformId,
                        name = channel.name,
                        windowKey = window.key,
                        windowLabel = WidgetFormatter.configLabel(channel, window.key),
                    )
                    val value = WidgetFormatter.value(channel, window.key)
                    result += WidgetOption(
                        entry = entry,
                        channel = channel,
                        valueText = value,
                        available = value != "—",
                        preferred = window.key == weeklyKey,
                    )
                }
            }

            channel.kind == ChannelKind.Quota && channel.platformId == "opencode-go" -> {
                val window = channel.windows.firstOrNull { it.key == "monthly" }
                    ?: channel.windows.firstOrNull { it.main }
                    ?: channel.windows.firstOrNull()
                val key = window?.key?.takeIf { it.isNotBlank() }
                val entry = WidgetEntry(
                    platformId = channel.platformId,
                    name = channel.name,
                    windowKey = key,
                    windowLabel = window?.let { WidgetFormatter.configLabel(channel, key) } ?: "月额度",
                )
                val value = WidgetFormatter.value(channel, key)
                result += WidgetOption(entry, channel, value, value != "—", true)
            }

            channel.kind == ChannelKind.Quota -> {
                val window = channel.windows.firstOrNull { it.main }
                    ?: channel.windows.firstOrNull()
                val entry = WidgetEntry(
                    platformId = channel.platformId,
                    name = channel.name,
                    windowKey = null,
                    windowLabel = window?.let { WidgetFormatter.configLabel(channel, null) } ?: "主额度",
                )
                val value = WidgetFormatter.value(channel, null)
                result += WidgetOption(entry, channel, value, value != "—", true)
            }

            else -> {
                val entry = WidgetEntry(channel.platformId, channel.name)
                val value = WidgetFormatter.value(channel)
                result += WidgetOption(entry, channel, value, value != "—", true)
            }
        }
    }
    // 旧选择里存在、当前快照里没有的条目：保留为不可用，让用户能移除。
    saved.forEach { entry ->
        val samePlatform = result.any { it.entry.platformId == entry.platformId }
        if (result.none { it.entry.entryKey == entry.entryKey } &&
            (entry.windowKey != null || !samePlatform)
        ) {
            result += WidgetOption(entry, null, "—", false, false)
        }
    }
    return result
}

internal fun optionLabel(option: WidgetOption): String = when {
    !option.entry.windowLabel.isNullOrBlank() -> option.entry.windowLabel
    option.channel?.kind == ChannelKind.Money -> "金额"
    option.channel?.kind == ChannelKind.Points -> "积分"
    option.channel?.kind == ChannelKind.Quota -> "主额度"
    else -> "不可用"
}

private fun windowOrder(window: WindowSnapshot): Int = when (window.key) {
    "weekly", "gemini-weekly" -> 0
    "5h", "gemini-5h" -> 1
    "3p-weekly" -> 2
    "3p-5h" -> 3
    "gemini-argon-wtu-weekly" -> 4
    "monthly" -> 5
    "daily" -> 6
    else -> 9
}
