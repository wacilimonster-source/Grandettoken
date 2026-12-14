package com.wacil.grandettoken.sync

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.wacil.grandettoken.sync.sync.RemoteLinkKind
import com.wacil.grandettoken.sync.sync.RemoteLinkSnapshot
import com.wacil.grandettoken.sync.sync.SyncCrypto
import com.wacil.grandettoken.sync.sync.SyncMerge
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RemoteScreen(
    state: SyncUiState,
    viewModel: SyncViewModel,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val links = state.merged?.remoteLinks.orEmpty()

    // 进入远程页时若距上次同步超过 10 秒，自动发起一次带 ETag 的轻量刷新，拿到最新链接。
    LaunchedEffect(Unit) {
        val now = System.currentTimeMillis() / 1000
        if (!state.loading && now - state.lastRefresh >= 10) {
            viewModel.refresh(manual = false)
        }
    }

    Column(modifier = modifier.fillMaxSize().background(Canvas)) {
        TopAppBar(
            title = { Text("远程控制", color = Tx, fontWeight = FontWeight.SemiBold, fontSize = 18.sp) },
            actions = {
                TextButton(
                    onClick = { viewModel.refresh(manual = true) },
                    enabled = !state.loading,
                ) {
                    Text(if (state.loading) "同步中…" else "刷新", color = Accent, fontSize = 13.sp)
                }
            },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = Surface1),
        )
        if (state.loading) {
            LinearProgressIndicator(
                modifier = Modifier.fillMaxWidth().height(2.dp),
                color = Accent,
                trackColor = Surface2,
            )
        }
        state.error?.let { err ->
            Text(
                text = err,
                color = Bad,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
        }

        if (links.isEmpty()) {
            Box(
                modifier = Modifier.fillMaxSize().padding(24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("暂无远程访问链接", color = Tx, fontWeight = FontWeight.Medium, fontSize = 15.sp)
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = "请在电脑端「设置 → 手机同步」开启『同步远程访问链接』，并确认 ZCode 或 Antigravity 已开启远程控制。",
                        color = Tx3,
                        fontSize = 12.sp,
                    )
                    Spacer(Modifier.height(14.dp))
                    OutlinedButton(onClick = { viewModel.refresh(manual = true) }) {
                        Text("立即拉取", color = Accent)
                    }
                }
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(links, key = { it.stableKey }) { link ->
                    val hash = remoteUrlHash(link.url)
                    val prevHash = state.openedRemoteHashes[link.stableKey]
                    val updated = prevHash != null && prevHash != hash
                    RemoteLinkCard(
                        link = link,
                        updated = updated,
                        onOpenChooser = {
                            if (openRemoteInBrowser(context, link, chooser = true)) {
                                viewModel.markRemoteOpened(link.stableKey, hash)
                            }
                        },
                        onOpenDefault = {
                            if (openRemoteInBrowser(context, link, chooser = false)) {
                                viewModel.markRemoteOpened(link.stableKey, hash)
                            }
                        },
                        onCopy = {
                            copyRemoteLink(context, link.url)
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun RemoteLinkCard(
    link: RemoteLinkSnapshot,
    updated: Boolean,
    onOpenChooser: () -> Unit,
    onOpenDefault: () -> Unit,
    onCopy: () -> Unit,
) {
    val badgeColor = when {
        link.stale -> Warn
        !link.enabled -> Tx3
        else -> Ok
    }
    val badgeText = when {
        link.stale -> "旧快照"
        !link.enabled -> "PC 未开启"
        else -> "可访问"
    }
    val kindTag = when (link.kind) {
        RemoteLinkKind.Zcode -> "ZCode"
        RemoteLinkKind.Antigravity -> "Antigravity"
        RemoteLinkKind.Unknown -> "未知"
    }

    Card(
        shape = RoundedCornerShape(14.dp),
        colors = CardDefaults.cardColors(containerColor = Surface2),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenChooser),
    ) {
        Column(modifier = Modifier.padding(14.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = link.label.ifBlank { kindTag },
                    color = Tx,
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.width(8.dp))
                RemoteBadge(text = badgeText, color = badgeColor)
                if (updated) {
                    Spacer(Modifier.width(6.dp))
                    RemoteBadge(text = "链接已更新", color = Accent)
                }
            }

            Spacer(Modifier.height(6.dp))
            val meta = buildString {
                append(link.host)
                if (link.accountHint.isNotBlank()) {
                    append(" · ")
                    append(link.accountHint)
                }
            }
            Text(
                text = meta,
                color = Tx2,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = "更新于 ${formatRemoteTime(link.updatedAt)}",
                color = Tx3,
                fontSize = 11.sp,
            )

            Spacer(Modifier.height(12.dp))
            val canUse = !link.stale && link.enabled
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Button(
                    onClick = onOpenChooser,
                    enabled = canUse,
                    modifier = Modifier.weight(1f),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text("选择浏览器打开", fontSize = 12.sp)
                }
                OutlinedButton(
                    onClick = onOpenDefault,
                    enabled = canUse,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                ) {
                    Text("默认打开", color = if (canUse) Tx else Tx3, fontSize = 12.sp)
                }
                TextButton(
                    onClick = onCopy,
                    enabled = canUse,
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp),
                ) {
                    Text("复制", color = if (canUse) Tx2 else Tx3, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun RemoteBadge(text: String, color: Color) {
    Box(
        modifier = Modifier
            .background(color.copy(alpha = 0.16f), RoundedCornerShape(6.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(text = text, color = color, fontSize = 10.sp, fontWeight = FontWeight.Medium)
    }
}

internal fun remoteUrlHash(url: String): String =
    SyncCrypto.hexEncode(SyncCrypto.sha256(url.toByteArray(Charsets.UTF_8))).take(16)

private fun openRemoteInBrowser(context: Context, link: RemoteLinkSnapshot, chooser: Boolean): Boolean {
    if (!SyncMerge.isValidRemoteUrl(link.kind, link.url)) {
        Toast.makeText(context, "链接未通过安全域名校验，已拦截", Toast.LENGTH_SHORT).show()
        return false
    }
    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(link.url)).apply {
        addCategory(Intent.CATEGORY_BROWSABLE)
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    val target = if (chooser) Intent.createChooser(intent, "选择浏览器打开") else intent
    return try {
        context.startActivity(target)
        true
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, "未找到可用的浏览器应用", Toast.LENGTH_SHORT).show()
        false
    } catch (_: Exception) {
        Toast.makeText(context, "无法打开链接，可尝试复制后粘贴到浏览器", Toast.LENGTH_SHORT).show()
        false
    }
}

private fun copyRemoteLink(context: Context, url: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    if (cm == null) {
        Toast.makeText(context, "剪贴板不可用", Toast.LENGTH_SHORT).show()
        return
    }
    cm.setPrimaryClip(ClipData.newPlainText("remote-link", url))
    Toast.makeText(context, "已复制远程链接", Toast.LENGTH_SHORT).show()
}

private fun formatRemoteTime(unixSec: Long): String {
    if (unixSec <= 0L) return "未知"
    val fmt = SimpleDateFormat("MM-dd HH:mm", Locale.getDefault())
    return fmt.format(Date(unixSec * 1000L))
}
