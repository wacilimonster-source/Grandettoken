package com.wacil.grandettoken.sync.widget

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.widget.Toast

abstract class BaseWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        WidgetUpdater.updateAll(context)
        WidgetSyncBridge.onWidgetShown(context)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: android.os.Bundle,
    ) {
        WidgetUpdater.updateAll(context)
        WidgetSyncBridge.onWidgetShown(context)
    }

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        appWidgetIds.forEach { WidgetStore.remove(context, it) }
        WidgetUpdater.updateAll(context)
    }

    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == WidgetUpdater.ACTION_REFRESH) {
            val now = System.currentTimeMillis()
            if (now - WidgetStore.lastManualRefresh(context) < 30_000L) {
                val msg = if (WidgetStore.isRefreshing(context)) {
                    "正在刷新中…"
                } else {
                    "刚刚已刷新，请稍后再试"
                }
                Toast.makeText(context, msg, Toast.LENGTH_SHORT).show()
                return
            }
            WidgetStore.markManualRefresh(context, now)
            WidgetStore.markRefreshing(context, now + 45_000L)
            WidgetUpdater.updateAll(context)
            WidgetRefreshWorker.enqueue(context)
            return
        }
        super.onReceive(context, intent)
    }
}

class StripWidgetProvider : BaseWidgetProvider()

class CardWidgetProvider : BaseWidgetProvider()
