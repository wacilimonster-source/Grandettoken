package com.wacil.grandettoken.sync

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.wacil.grandettoken.sync.sync.GroupInfo
import com.wacil.grandettoken.sync.sync.GroupRepository
import com.wacil.grandettoken.sync.sync.JoinResult
import com.wacil.grandettoken.sync.sync.MergedSnapshot
import com.wacil.grandettoken.sync.sync.RefreshResult
import com.wacil.grandettoken.sync.sync.SyncScheduler
import com.wacil.grandettoken.sync.widget.WidgetSyncBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class SyncUiState(
    val initialized: Boolean = false,
    val group: GroupInfo? = null,
    val merged: MergedSnapshot? = null,
    val manualRefreshing: Boolean = false,
    val backgroundSyncing: Boolean = false,
    val error: String? = null,
    val lastRefresh: Long = 0,
    val loggedIn: Boolean = false,
    val backgroundMinutes: Int = 15,
    val openedRemoteHashes: Map<String, String> = emptyMap(),
    val remoteDeviceAliases: Map<String, String> = emptyMap(),
    val pinnedRemoteDevices: Set<String> = emptySet(),
    val remotePreferChooser: Boolean = false,
) {
    val loading: Boolean get() = manualRefreshing || backgroundSyncing
}

class SyncViewModel(app: Application) : AndroidViewModel(app) {
    private val repo = GroupRepository(app)
    private val _state = MutableStateFlow(SyncUiState())
    val state = _state.asStateFlow()
    private var pollJob: Job? = null
    private var wantsPolling = false
    private var pendingRefresh = false

    init {
        viewModelScope.launch {
            val loaded = withContext(Dispatchers.IO) { loadInitialState() }
            _state.value = loaded
            if (wantsPolling && loaded.group != null) {
                startPolling()
            }
            if (pendingRefresh && loaded.group != null) {
                pendingRefresh = false
                refresh(manual = false)
            }
        }
    }

    private fun loadInitialState(): SyncUiState {
        val info = repo.info()
        return SyncUiState(
            initialized = true,
            group = info,
            merged = repo.cached(),
            lastRefresh = info?.lastRefresh ?: 0,
            loggedIn = info?.hasToken == true,
            backgroundMinutes = info?.backgroundMinutes ?: 15,
            openedRemoteHashes = repo.openedRemoteHashes(),
            remoteDeviceAliases = repo.remoteDeviceAliases(),
            pinnedRemoteDevices = repo.pinnedRemoteDevices(),
            remotePreferChooser = repo.remotePreferChooser(),
        )
    }

    fun join(code: String, onSuccess: () -> Unit) {
        if (code.isBlank()) {
            _state.update { it.copy(error = "请填写同步码") }
            return
        }
        viewModelScope.launch {
            _state.update { it.copy(manualRefreshing = true, error = null) }
            when (val r = repo.join(code)) {
                is JoinResult.Success -> {
                    val info = withContext(Dispatchers.IO) { repo.info() }
                    _state.update {
                        it.copy(
                            initialized = true,
                            group = info,
                            merged = r.merged,
                            manualRefreshing = false,
                            backgroundSyncing = false,
                            error = null,
                            lastRefresh = System.currentTimeMillis() / 1000,
                            loggedIn = info?.hasToken == true,
                            backgroundMinutes = info?.backgroundMinutes ?: 15,
                        )
                    }
                    SyncScheduler.schedule(getApplication(), info?.backgroundMinutes ?: 15)
                    NotificationHelper.onJoin(getApplication(), r.merged)
                    WidgetSyncBridge.onGroupChanged(getApplication())
                    startPolling()
                    onSuccess()
                }
                is JoinResult.Error -> _state.update {
                    it.copy(manualRefreshing = false, error = r.message)
                }
            }
        }
    }

    fun refresh(manual: Boolean = false) {
        if (!_state.value.initialized) {
            pendingRefresh = true
            return
        }
        if (_state.value.group == null) return
        viewModelScope.launch {
            _state.update {
                if (manual) it.copy(manualRefreshing = true)
                else it.copy(backgroundSyncing = true)
            }
            fun SyncUiState.finishRefresh(): SyncUiState =
                if (manual) copy(manualRefreshing = false) else copy(backgroundSyncing = false)
            when (val r = repo.refresh(force = manual)) {
                is RefreshResult.Loaded -> {
                    val hasTok = withContext(Dispatchers.IO) { repo.hasToken() }
                    _state.update {
                        it.finishRefresh().copy(
                            merged = r.merged,
                            error = null,
                            lastRefresh = System.currentTimeMillis() / 1000,
                            loggedIn = hasTok,
                        )
                    }
                    NotificationHelper.onRefreshResult(getApplication(), r, r.merged)
                    WidgetSyncBridge.onRefreshResult(getApplication(), r)
                }
                is RefreshResult.NotModified -> {
                    val hasTok = withContext(Dispatchers.IO) { repo.hasToken() }
                    _state.update {
                        it.finishRefresh().copy(
                            merged = r.merged ?: it.merged,
                            error = null,
                            lastRefresh = System.currentTimeMillis() / 1000,
                            loggedIn = hasTok,
                        )
                    }
                    NotificationHelper.onRefreshResult(
                        getApplication(),
                        r,
                        r.merged ?: _state.value.merged,
                    )
                    WidgetSyncBridge.onRefreshResult(getApplication(), r)
                }
                is RefreshResult.RateLimited -> {
                    _state.update {
                        it.finishRefresh().copy(error = "请求太频繁,稍后再试")
                    }
                    WidgetSyncBridge.onRefreshResult(getApplication(), r)
                }
                is RefreshResult.NoGroup -> {
                    _state.update {
                        it.copy(
                            group = null,
                            merged = null,
                            manualRefreshing = false,
                            backgroundSyncing = false,
                            loggedIn = false,
                        )
                    }
                    NotificationHelper.onRefreshResult(getApplication(), r, null)
                    WidgetSyncBridge.onRefreshResult(getApplication(), r)
                }
                is RefreshResult.Error -> {
                    val hasTok = if (r.code == "SYNC_AUTH") false else withContext(Dispatchers.IO) { repo.hasToken() }
                    _state.update {
                        it.finishRefresh().copy(
                            error = r.message,
                            loggedIn = hasTok,
                        )
                    }
                    NotificationHelper.onRefreshResult(getApplication(), r, _state.value.merged)
                    WidgetSyncBridge.onRefreshResult(getApplication(), r)
                }
            }
        }
    }

    fun setBackgroundMinutes(minutes: Int) {
        repo.setBackgroundMinutes(minutes)
        _state.update { it.copy(backgroundMinutes = minutes) }
    }

    fun loginClientId(): String? = repo.loginClientId()

    fun saveLoginClientId(clientId: String) = repo.saveLoginClientId(clientId)

    fun githubLogin(): String? = repo.githubLogin()

    fun completeLogin(token: String, login: String) {
        repo.setToken(token)
        repo.saveGithubLogin(login)
        _state.update { it.copy(loggedIn = true) }
        startPolling()
        refresh(true)
    }

    suspend fun verifyTokenRead(token: String) = repo.verifyTokenRead(token)

    fun logout() {
        stopPolling()
        repo.logout()
        _state.value = SyncUiState(
            initialized = true,
            remotePreferChooser = repo.remotePreferChooser(),
        )
        WidgetSyncBridge.onGroupChanged(getApplication())
    }

    fun clearCache() {
        repo.clearCache()
        _state.update { it.copy(merged = null) }
        WidgetSyncBridge.onGroupChanged(getApplication())
    }

    fun disconnectGitHub() {
        repo.disconnectGitHub()
        _state.update { it.copy(loggedIn = false) }
    }

    fun markRemoteOpened(key: String, urlHash: String) {
        repo.markRemoteOpened(key, urlHash)
        _state.update { it.copy(openedRemoteHashes = it.openedRemoteHashes + (key to urlHash)) }
    }

    fun setRemoteDeviceAlias(groupKey: String, alias: String) {
        repo.saveRemoteDeviceAlias(groupKey, alias)
        _state.update { it.copy(remoteDeviceAliases = repo.remoteDeviceAliases()) }
    }

    fun toggleRemoteDevicePinned(groupKey: String) {
        val nextPinned = groupKey !in _state.value.pinnedRemoteDevices
        repo.setRemoteDevicePinned(groupKey, nextPinned)
        _state.update { it.copy(pinnedRemoteDevices = repo.pinnedRemoteDevices()) }
    }

    fun setRemotePreferChooser(preferChooser: Boolean) {
        repo.saveRemotePreferChooser(preferChooser)
        _state.update { it.copy(remotePreferChooser = preferChooser) }
    }

    fun startPolling() {
        wantsPolling = true
        if (!_state.value.initialized || _state.value.group == null) return
        if (pollJob?.isActive == true) return
        pollJob = viewModelScope.launch {
            while (true) {
                delay(if (_state.value.loggedIn) 60_000L else 300_000L)
                refresh()
            }
        }
    }

    fun stopPolling() {
        wantsPolling = false
        pollJob?.cancel()
        pollJob = null
    }
}
