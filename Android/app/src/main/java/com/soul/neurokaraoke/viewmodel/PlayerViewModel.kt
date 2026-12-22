package com.soul.neurokaraoke.viewmodel

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.C
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.soul.neurokaraoke.data.PlaylistCatalog
import com.soul.neurokaraoke.data.SongCache
import com.soul.neurokaraoke.data.api.NeuroKaraokeApi
import com.soul.neurokaraoke.data.api.RadioApi
import com.soul.neurokaraoke.data.model.Artist
import com.soul.neurokaraoke.data.model.Playlist
import com.soul.neurokaraoke.data.model.Singer
import com.soul.neurokaraoke.data.model.Song
import com.soul.neurokaraoke.data.repository.AuthRepository
import com.soul.neurokaraoke.data.repository.RecentlyPlayedStore
import com.soul.neurokaraoke.data.repository.SettingsRepository
import com.soul.neurokaraoke.data.repository.SongRepository
import com.soul.neurokaraoke.data.util.PlaybackShuffle
import com.soul.neurokaraoke.service.MediaPlaybackService
import com.soul.neurokaraoke.service.PlaybackQueueStore
import com.soul.neurokaraoke.service.toQueueMediaItem
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.MoreExecutors
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

data class PlayerUiState(
    val songs: List<Song> = emptyList(),
    val allSongs: List<Song> = emptyList(),
    val isLoadingAllSongs: Boolean = false,
    val allSongsLoaded: Boolean = false,
    val currentSong: Song? = null,
    val isPlaying: Boolean = false,
    val progress: Float = 0f,
    val currentPosition: Long = 0L,
    val duration: Long = 0L,
    val isLoading: Boolean = false,
    val error: String? = null,
    val currentPlaylistId: String? = null,
    val isShuffleEnabled: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val availablePlaylists: List<Playlist> = emptyList(),
    val currentPlaylist: Playlist? = null,
    val queue: List<Song> = emptyList(),
    val sleepTimerEndTimeMs: Long? = null,
    val sleepTimerRemainingMs: Long = 0L,
    val sleepTimerEndOfSong: Boolean = false,
    val apiArtists: List<Artist> = emptyList(),
    val isLoadingArtists: Boolean = false,
    val isRadioMode: Boolean = false,
    val radioListenerCount: Int = 0,
    // True when the current queue is a user-supplied set (downloads, user playlist, etc.)
    // and end-of-queue should NOT pull random songs from all playlists.
    val isCustomQueue: Boolean = false,
    val afterQueue: AfterQueuePreview? = null
)

data class PlaybackProgress(
    val progress: Float = 0f,
    val currentPosition: Long = 0L,
    val duration: Long = 0L
)

enum class RepeatMode {
    OFF, ONE, ALL
}

const val AFTER_QUEUE_LIMIT = 10

enum class AfterQueueKind {
    REPEAT_ALL,
    REPEAT_ALL_SHUFFLE
}

data class AfterQueuePreview(
    val kind: AfterQueueKind,
    val songs: List<Song>
)

class PlayerViewModel(
    application: Application
) : AndroidViewModel(application) {

    private val repository: SongRepository = SongRepository()
    private val playlistCatalog: PlaylistCatalog = PlaylistCatalog(application)
    private val songCache: SongCache = SongCache(application)
    private val api: NeuroKaraokeApi = NeuroKaraokeApi()
    private val radioApi: RadioApi = RadioApi()
    private val authRepository: AuthRepository = AuthRepository(application)
    private val prefs = application.getSharedPreferences("playback_state", Context.MODE_PRIVATE)
    private val guestId: String = Settings.Secure.ANDROID_ID ?: java.util.UUID.randomUUID().toString()

    private val _uiState = MutableStateFlow(PlayerUiState())
    val uiState: StateFlow<PlayerUiState> = _uiState.asStateFlow()

    private val _playbackProgress = MutableStateFlow(PlaybackProgress())
    val playbackProgress: StateFlow<PlaybackProgress> = _playbackProgress.asStateFlow()

    private var progressJob: Job? = null
    private var sleepTimerJob: Job? = null
    private var radioPollingJob: Job? = null
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null
    private var playerListener: Player.Listener? = null
    private var hasRestoredState = false
    private var isRestoringState = false
    private var savedResumePosition: Long = 0L  // Position to seek to when resuming after restore

    // Cold-start restore of the saved queue (see PlaybackQueueStore)
    private var queueRestoreJob: Job? = null

    // Real catalog song behind the radio's now-playing entry (see catalogSongFor)
    @Volatile
    private var radioCatalogSong: Song? = null
    @Volatile
    private var isCleared = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private var pendingShuffleOrderSent = false

    // Crossfade state
    private var crossfadeJob: Job? = null
    private var isCrossfading = false

    // Play count reporting — track which songs already reported this session
    private val playCountReported = mutableSetOf<String>()

    init {
        // Ensure settings are initialized
        SettingsRepository.initialize(application)
        RecentlyPlayedStore.initialize(application)
        // Restore last played song immediately (before anything else)
        // so the mini player shows the correct song instantly
        restorePlaybackState()
        // Load available playlists on startup
        loadAvailablePlaylists()
        // Try to load cached songs for instant access
        loadCachedSongs()
        // Initialize media controller connection
        initializeMediaController()
        // Observe normalize volume setting
        observeNormalizeVolume()
    }

    /**
     * Load songs from local cache for instant access
     */
    fun loadCachedSongs() {
        viewModelScope.launch {
            if (songCache.isSetupComplete()) {
                val cachedSongs = songCache.getCachedSongs()
                if (cachedSongs.isNotEmpty()) {
                    // Pre-populate with cached songs for instant display,
                    // but don't mark as fully loaded — loadAllSongs() will
                    // check for staleness and refresh if new setlists exist
                    _uiState.value = _uiState.value.copy(
                        allSongs = cachedSongs
                    )
                }
            }
        }
    }

    /**
     * Observe the normalize volume setting and toggle LoudnessEnhancer accordingly.
     */
    private fun observeNormalizeVolume() {
        viewModelScope.launch {
            SettingsRepository.normalizeVolume.collect { enabled ->
                com.soul.neurokaraoke.audio.EqualizerManager.setNormalizeVolume(enabled)
            }
        }
    }


    /**
     * Public method for Activity lifecycle to force-save playback state
     */
    fun savePlaybackStateNow() {
        isRestoringState = false
        savePlaybackState(synchronous = true)
    }

    /**
     * Save playback state to SharedPreferences
     * Saves full song details for instant restoration without API call
     */
    private fun savePlaybackState(synchronous: Boolean = false) {
        // Don't save during restore phase or radio mode
        if (isRestoringState || _uiState.value.isRadioMode) return

        val song = _uiState.value.currentSong ?: return
        val position = mediaController?.currentPosition ?: _playbackProgress.value.currentPosition
        val duration = mediaController?.duration?.takeIf { it > 0 }
            ?: _playbackProgress.value.duration.takeIf { it > 0 }
            ?: _uiState.value.duration
        val editor = prefs.edit()
            .putString("last_song_id", song.id)
            .putString("last_song_title", song.title)
            .putString("last_song_artist", song.artist)
            .putString("last_song_cover_url", song.coverUrl)
            .putString("last_song_audio_url", song.audioUrl)
            .putString("last_song_singer", song.singer.name)
            .putString("last_song_cover_artists", song.coverArtists)
            .putString("last_song_art_credit", song.artCredit)
            .putString("last_playlist_id", _uiState.value.currentPlaylistId)
            .putLong("last_position", position)
            .putLong("last_duration", duration)
        // Only fsync synchronously on lifecycle stop/destroy; routine saves use apply()
        if (synchronous) editor.commit() else editor.apply()
    }

    /**
     * Restore playback state from SharedPreferences
     * Instantly shows last played song without waiting for API
     */
    private fun restorePlaybackState() {
        if (hasRestoredState) return
        hasRestoredState = true
        isRestoringState = true  // Prevent saving during restore

        val songId = prefs.getString("last_song_id", null) ?: run {
            isRestoringState = false
            return
        }
        val title = prefs.getString("last_song_title", null) ?: run {
            isRestoringState = false
            return
        }
        val artist = prefs.getString("last_song_artist", "") ?: ""
        val coverUrl = prefs.getString("last_song_cover_url", "") ?: ""
        val audioUrl = prefs.getString("last_song_audio_url", "") ?: ""
        val singerName = prefs.getString("last_song_singer", "NEURO") ?: "NEURO"
        val coverArtists = prefs.getString("last_song_cover_artists", "") ?: ""
        val artCredit = prefs.getString("last_song_art_credit", null)
        val playlistId = prefs.getString("last_playlist_id", null)

        // Restore song immediately from saved data
        val singer = try {
            Singer.valueOf(singerName)
        } catch (e: Exception) {
            Singer.NEURO
        }

        val restoredSong = Song(
            id = songId,
            title = title,
            artist = artist,
            coverUrl = coverUrl,
            audioUrl = audioUrl,
            singer = singer,
            coverArtists = coverArtists,
            artCredit = artCredit
        )

        val savedPosition = prefs.getLong("last_position", 0L)
        val savedDuration = prefs.getLong("last_duration", 0L)
        savedResumePosition = savedPosition
        val restoredProgress = if (savedDuration > 0) {
            (savedPosition.toFloat() / savedDuration.toFloat()).coerceIn(0f, 1f)
        } else 0f

        // Restore repeat mode and shuffle state
        val savedRepeatName = prefs.getString("repeat_mode", null)
        val repeatMode = if (savedRepeatName != null) {
            try { RepeatMode.valueOf(savedRepeatName) } catch (e: Exception) { RepeatMode.OFF }
        } else RepeatMode.OFF
        val savedShuffle = prefs.getBoolean("shuffle_enabled", false)

        _playbackProgress.value = PlaybackProgress(
            progress = restoredProgress,
            currentPosition = savedPosition,
            duration = savedDuration
        )
        _uiState.value = _uiState.value.copy(
            currentSong = restoredSong,
            currentPlaylistId = playlistId,
            duration = savedDuration,
            repeatMode = repeatMode,
            isShuffleEnabled = savedShuffle
        )

        // Allow saving again after service has settled (5 seconds)
        viewModelScope.launch {
            delay(5000)
            isRestoringState = false
        }
    }

    @OptIn(UnstableApi::class)
    private fun initializeMediaController() {
        val context = getApplication<Application>()
        val sessionToken = SessionToken(
            context,
            ComponentName(context, MediaPlaybackService::class.java)
        )

        controllerFuture = MediaController.Builder(context, sessionToken).buildAsync()
        controllerFuture?.addListener({
            if (isCleared) return@addListener
            mediaController = controllerFuture?.get()
            setupPlayerListener()
        }, MoreExecutors.directExecutor())
    }

    private fun setupPlayerListener() {
        // Remove any previously added listener to avoid duplicates
        playerListener?.let { mediaController?.removeListener(it) }

        val listener = object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                _uiState.value = _uiState.value.copy(isPlaying = isPlaying)
                if (isPlaying) {
                    startProgressUpdates()
                    savePlaybackState()
                } else {
                    stopProgressUpdates()
                    savePlaybackState()
                }
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                when (playbackState) {
                    Player.STATE_ENDED -> handleSongEnded()
                    Player.STATE_READY -> {
                        val duration = mediaController?.duration?.coerceAtLeast(0L) ?: 0L
                        val currentPos = _playbackProgress.value.currentPosition
                        val progress = if (duration > 0) (currentPos.toFloat() / duration).coerceIn(0f, 1f) else 0f
                        _playbackProgress.value = _playbackProgress.value.copy(
                            progress = progress,
                            duration = duration
                        )
                        _uiState.value = _uiState.value.copy(
                            duration = duration,
                            currentSong = _uiState.value.currentSong?.copy(duration = duration)
                        )
                    }
                    Player.STATE_BUFFERING -> { }
                    Player.STATE_IDLE -> { }
                }
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                // Don't let stale service data overwrite restored song or radio metadata
                if (isRestoringState || _uiState.value.isRadioMode) return

                mediaItem?.mediaId?.let { mediaId ->
                    val song = _uiState.value.queue.find { it.id == mediaId }
                        ?: _uiState.value.songs.find { it.id == mediaId }
                        ?: _uiState.value.allSongs.find { it.id == mediaId }
                        ?: mediaItem.mediaMetadata.let { md ->
                            // Fallback: synthesize a Song from MediaItem metadata so the UI
                            // (lyrics + cover) updates even when the song isn't cached locally.
                            Song(
                                id = mediaId,
                                title = md.title?.toString() ?: "Unknown",
                                artist = md.artist?.toString() ?: "",
                                coverUrl = md.artworkUri?.toString() ?: "",
                                audioUrl = mediaItem.localConfiguration?.uri?.toString() ?: "",
                                singer = _uiState.value.currentSong?.singer ?: Singer.NEURO
                            )
                        }
                    if (song.id != _uiState.value.currentSong?.id) {
                        _playbackProgress.value = PlaybackProgress(
                            progress = 0f,
                            currentPosition = 0L,
                            duration = song.duration
                        )
                        _uiState.value = _uiState.value.copy(
                            currentSong = song
                        )
                        // Refresh queue order whenever we transition to a new song,
                        // especially important for keeping the "Up Next" accurate.
                        refreshQueueFromPlayer()
                        refreshAfterQueuePreview()
                        savePlaybackState()
                    }
                }
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) {
                _uiState.value = _uiState.value.copy(isShuffleEnabled = shuffleModeEnabled)
                refreshQueueFromPlayer()
                refreshAfterQueuePreview(force = true)
                // Persist change so it survives service/app restarts
                prefs.edit().putBoolean("shuffle_enabled", shuffleModeEnabled).apply()
            }

            override fun onTimelineChanged(timeline: Timeline, reason: Int) {
                val playlistChanged = reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED
                if (playlistChanged && mediaController?.shuffleModeEnabled == true) {
                    refreshQueueFromPlayer()
                }
                refreshAfterQueuePreview(force = playlistChanged)
            }

            override fun onRepeatModeChanged(repeatMode: Int) {
                val mode = when (repeatMode) {
                    Player.REPEAT_MODE_ONE -> RepeatMode.ONE
                    Player.REPEAT_MODE_ALL -> RepeatMode.ALL
                    else -> RepeatMode.OFF
                }
                _uiState.value = _uiState.value.copy(repeatMode = mode)
                refreshAfterQueuePreview(force = true)
                // Persist change so it survives service/app restarts
                prefs.edit().putString("repeat_mode", mode.name).apply()
            }
        }
        playerListener = listener
        mediaController?.addListener(listener)

        // Re-sync repeat mode and shuffle to the player
        // (handles service restart where the new player has default settings)
        mediaController?.repeatMode = when (_uiState.value.repeatMode) {
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
        }
        mediaController?.shuffleModeEnabled = _uiState.value.isShuffleEnabled

        restoreQueueOnConnect()
    }

    /**
     * Runs once the controller connects. A fresh service (cold start) has an empty player:
     * rebuild the saved queue and load it PAUSED at the saved position — opening the app
     * must never start playback by itself. If the service is still alive with items,
     * keep its queue and only restore whether it was a custom queue.
     */
    private fun restoreQueueOnConnect() {
        val controller = mediaController ?: return
        val currentSong = _uiState.value.currentSong

        if (controller.mediaItemCount > 0 || currentSong == null || _uiState.value.isRadioMode) {
            refreshQueueFromPlayer()
            val playerMediaId = controller.currentMediaItem?.mediaId ?: return
            viewModelScope.launch {
                val saved = PlaybackQueueStore.load(getApplication()) ?: return@launch
                if (saved.isAllSongs || saved.songs.any { it.id == playerMediaId }) {
                    _uiState.value = _uiState.value.copy(isCustomQueue = saved.isCustom)
                }
            }
            return
        }

        val position = savedResumePosition
        queueRestoreJob = viewModelScope.launch {
            val saved = PlaybackQueueStore.load(getApplication())
            val candidates = when {
                saved == null -> emptyList()
                saved.isAllSongs -> _uiState.value.allSongs.ifEmpty { songCache.getCachedSongs() }
                else -> saved.songs
            }
            val queue = if (candidates.any { it.id == currentSong.id }) candidates else listOf(currentSong)
            val index = queue.indexOfFirst { it.id == currentSong.id }

            // Something else started playing while we were reading — leave it alone
            if (isCleared || controller.mediaItemCount > 0 || _uiState.value.currentSong?.id != currentSong.id) {
                return@launch
            }

            _uiState.value = _uiState.value.copy(
                queue = queue,
                isCustomQueue = saved?.isCustom ?: false
            )
            controller.shuffleModeEnabled = _uiState.value.isShuffleEnabled
            controller.setMediaItems(queue.map(Song::toQueueMediaItem), index, position)
            controller.playWhenReady = false
            controller.prepare()
            savedResumePosition = 0L
            refreshQueueFromPlayer()
        }
    }

    /** Persist the queue just handed to the player so a cold start can rebuild it. */
    private fun persistQueue(queue: List<Song>) {
        val state = _uiState.value
        if (state.isRadioMode) return
        val isAllSongs = !state.isCustomQueue &&
            state.allSongs.isNotEmpty() &&
            queue.size == state.allSongs.size &&
            queue == state.allSongs
        PlaybackQueueStore.save(getApplication(), queue, state.isCustomQueue, isAllSongs)
    }

    /**
     * Reconstructs the queue from the player's current timeline and shuffle order.
     * This ensures the "Up Next" list in the UI accurately reflects what will play next.
     */
    private fun refreshQueueFromPlayer() {
        val controller = mediaController ?: return
        val count = controller.mediaItemCount
        if (count == 0) return

        val currentState = _uiState.value
        val newQueue = ArrayList<Song>(count)
        val currentIdx = controller.currentMediaItemIndex
        if (currentIdx == C.INDEX_UNSET) return

        // Pre-index catalogs in O(N) once so timeline reconstruction is O(N) instead of O(N^2)
        val songById = HashMap<String, Song>(
            currentState.allSongs.size + currentState.songs.size + currentState.queue.size
        )
        for (s in currentState.queue) songById[s.id] = s
        for (s in currentState.songs) songById[s.id] = s
        for (s in currentState.allSongs) songById[s.id] = s

        var nextIdx = currentIdx
        val seen = HashSet<Int>(count)

        // Follow the "next" links in the player's timeline (respects shuffle mode)
        while (nextIdx != C.INDEX_UNSET && seen.add(nextIdx) && newQueue.size < count) {
            val mediaItem = controller.getMediaItemAt(nextIdx)
            val mediaId = mediaItem.mediaId

            val song = songById[mediaId] ?: Song(
                id = mediaId,
                title = mediaItem.mediaMetadata.title?.toString() ?: "Unknown",
                artist = mediaItem.mediaMetadata.artist?.toString() ?: "",
                coverUrl = mediaItem.mediaMetadata.artworkUri?.toString() ?: "",
                audioUrl = mediaItem.localConfiguration?.uri?.toString() ?: "",
                singer = Singer.NEURO
            )

            newQueue.add(song)

            // Ask the timeline for the next index, respecting the current shuffle state
            nextIdx = controller.currentTimeline.getNextWindowIndex(
                nextIdx,
                Player.REPEAT_MODE_OFF,
                controller.shuffleModeEnabled
            )
        }

        // If we didn't find the current song in the loop for some reason, don't wipe the queue
        if (newQueue.isNotEmpty()) {
            _uiState.value = _uiState.value.copy(queue = newQueue)
        }
    }

    private fun songForMediaItem(mediaItem: MediaItem): Song {
        val mediaId = mediaItem.mediaId
        val state = _uiState.value
        return state.queue.firstOrNull { it.id == mediaId }
            ?: state.songs.firstOrNull { it.id == mediaId }
            ?: state.allSongs.firstOrNull { it.id == mediaId }
            ?: run {
                val md = mediaItem.mediaMetadata
                Song(
                    id = mediaId,
                    title = md.title?.toString() ?: "Unknown",
                    artist = md.artist?.toString() ?: "",
                    coverUrl = md.artworkUri?.toString() ?: "",
                    audioUrl = mediaItem.localConfiguration?.uri?.toString() ?: "",
                    singer = state.currentSong?.singer ?: Singer.NEURO
                )
            }
    }

    private fun sendPendingShuffleOrder(order: IntArray?) {
        if (order == null && !pendingShuffleOrderSent) return
        val controller = mediaController
        if (controller == null) {
            pendingShuffleOrderSent = false
            return
        }
        pendingShuffleOrderSent = order != null
        val args = android.os.Bundle().apply {
            order?.let { putIntArray(MediaPlaybackService.EXTRA_PENDING_SHUFFLE_ORDER, it) }
        }
        mainHandler.post {
            controller.sendCustomCommand(
                SessionCommand(MediaPlaybackService.ACTION_SET_PENDING_SHUFFLE_ORDER, android.os.Bundle.EMPTY),
                args
            )
        }
    }

    private fun clearAfterQueuePreview() {
        if (_uiState.value.afterQueue != null) _uiState.value = _uiState.value.copy(afterQueue = null)
        sendPendingShuffleOrder(null)
    }

    /** Shows the next cycle under "After queue" once fewer than [AFTER_QUEUE_LIMIT] songs remain. */
    private fun refreshAfterQueuePreview(force: Boolean = false) {
        val controller = mediaController
        val state = _uiState.value
        val count = controller?.mediaItemCount ?: 0
        val currentIndex = controller?.currentMediaItemIndex ?: C.INDEX_UNSET
        if (controller == null || state.isRadioMode || count == 0 || currentIndex == C.INDEX_UNSET) {
            clearAfterQueuePreview()
            return
        }

        val upNextCount = (state.queue.size - 1).coerceAtLeast(0)
        val kind = when {
            state.repeatMode != RepeatMode.ALL -> {
                clearAfterQueuePreview()
                return
            }
            state.isShuffleEnabled -> AfterQueueKind.REPEAT_ALL_SHUFFLE
            else -> AfterQueueKind.REPEAT_ALL
        }
        if (upNextCount >= AFTER_QUEUE_LIMIT) {
            clearAfterQueuePreview()
            return
        }
        if (!force && state.afterQueue?.kind == kind) return

        val songs: List<Song> = when (kind) {
            AfterQueueKind.REPEAT_ALL ->
                (0 until minOf(count, AFTER_QUEUE_LIMIT))
                    .map { songForMediaItem(controller.getMediaItemAt(it)) }
            AfterQueueKind.REPEAT_ALL_SHUFFLE -> {
                val wrapTarget = controller.currentTimeline.getFirstWindowIndex(true)
                if (wrapTarget == C.INDEX_UNSET) {
                    clearAfterQueuePreview()
                    return
                }
                val order = PlaybackShuffle.freshOrder(count, wrapTarget)
                sendPendingShuffleOrder(order)
                order.take(AFTER_QUEUE_LIMIT).map { songForMediaItem(controller.getMediaItemAt(it)) }
            }
        }
        if (kind != AfterQueueKind.REPEAT_ALL_SHUFFLE) sendPendingShuffleOrder(null)
        _uiState.value = _uiState.value.copy(afterQueue = AfterQueuePreview(kind, songs))
    }

    private var lastPeriodicSaveTime = 0L

    private fun startProgressUpdates() {
        progressJob?.cancel()
        progressJob = viewModelScope.launch {
            while (isActive) {
                val controller = mediaController
                if (controller == null) {
                    delay(100L)
                    continue
                }
                val position = controller.currentPosition.coerceAtLeast(0L)
                val duration = controller.duration.coerceAtLeast(1L)
                val progress = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f

                // Emit progress on its own StateFlow so unrelated screens and app-level
                // roots never recompose at 10Hz during playback.
                val prev = _playbackProgress.value
                if (prev.currentPosition != position || prev.duration != duration) {
                    _playbackProgress.value = PlaybackProgress(
                        progress = progress,
                        currentPosition = position,
                        duration = duration
                    )
                }

                // Report play count once song has played for 30+ seconds
                val songForPlayCount = _uiState.value.currentSong
                if (songForPlayCount != null &&
                    !_uiState.value.isRadioMode &&
                    position >= 30_000L &&
                    playCountReported.add(songForPlayCount.id)
                ) {
                    val sid = songForPlayCount.id
                    val token = authRepository.currentUser.value?.apiToken
                        ?: authRepository.currentUser.value?.accessToken
                    viewModelScope.launch { api.reportPlayCount(sid, token, guestId) }
                }

                // Crossfade: detect when near end of song and trigger fade + next
                val crossfadeSec = SettingsRepository.crossfadeDuration.value
                if (crossfadeSec > 0 && duration > 0 && !isCrossfading && !_uiState.value.isRadioMode) {
                    val crossfadeMs = crossfadeSec * 1000L
                    val remaining = duration - position
                    // Trigger when remaining time = half crossfade so total fade
                    // duration = crossfadeMs (half outgoing, half incoming).
                    if (remaining in 1..(crossfadeMs / 2) && controller.hasNextMediaItem()) {
                        startCrossfade(crossfadeMs, remaining)
                    }
                }

                // Periodically save state every 30 seconds for position persistence
                val now = System.currentTimeMillis()
                if (now - lastPeriodicSaveTime >= 30_000L) {
                    lastPeriodicSaveTime = now
                    savePlaybackState()
                }

                delay(100L) // Faster updates for smoother lyrics sync
            }
        }
    }

    /**
     * Crossfade: fade out current song volume over the remaining time,
     * then skip to next song and fade volume back in.
     */
    private fun startCrossfade(crossfadeMs: Long, remainingMs: Long) {
        isCrossfading = true
        crossfadeJob?.cancel()
        crossfadeJob = viewModelScope.launch {
            val controller = mediaController ?: run { isCrossfading = false; return@launch }
            val steps = 16
            // Use the smaller of (remainingMs, half crossfade) so we never run past
            // the song's natural end while fading out.
            val outDelay = (remainingMs.coerceAtMost(crossfadeMs / 2) / steps).coerceAtLeast(8L)
            val inDelay = ((crossfadeMs / 2) / steps).coerceAtLeast(8L)

            // Fade outgoing track
            for (i in steps - 1 downTo 0) {
                if (!isActive) break
                controller.volume = i.toFloat() / steps
                delay(outDelay)
            }

            // Hop to next at zero volume — perceived overlap because next track
            // starts immediately at low volume.
            if (isActive && controller.hasNextMediaItem()) {
                controller.seekToNextMediaItem()
            }

            // Fade incoming track up
            for (i in 1..steps) {
                if (!isActive) break
                controller.volume = i.toFloat() / steps
                delay(inDelay)
            }

            controller.volume = 1f
            isCrossfading = false
        }
    }

    private fun stopProgressUpdates() {
        progressJob?.cancel()
        progressJob = null
    }

    private fun handleSongEnded() {
        // Crossfade already handled the transition — don't double-skip
        if (isCrossfading) return

        // Check sleep timer "end of song" mode
        if (_uiState.value.sleepTimerEndOfSong) {
            _uiState.value = _uiState.value.copy(sleepTimerEndOfSong = false)
            mediaController?.pause()
            return
        }

        // When gapless is off, insert a brief pause before the next song
        val gapless = SettingsRepository.gaplessPlayback.value
        if (!gapless) {
            viewModelScope.launch {
                delay(500L) // Half-second gap between songs
                advanceAfterSongEnded()
            }
        } else {
            advanceAfterSongEnded()
        }
    }

    private fun advanceAfterSongEnded() {
        when (_uiState.value.repeatMode) {
            RepeatMode.ONE -> {
                mediaController?.seekTo(0)
                mediaController?.play()
            }
            RepeatMode.ALL -> {
                playNext(wrapAround = true)
            }
            RepeatMode.OFF -> {
                playNext(wrapAround = false)
            }
        }
    }

    /**
     * Load songs from a playlist
     */
    fun loadPlaylist(playlistId: String) {
        if (_uiState.value.currentPlaylistId == playlistId && _uiState.value.songs.isNotEmpty()) {
            return // Already loaded
        }

        viewModelScope.launch {
            _uiState.value = _uiState.value.copy(isLoading = true, error = null)

            val playlist = _uiState.value.availablePlaylists.find { it.id == playlistId }

            repository.getPlaylistSongs(playlistId).fold(
                onSuccess = { songs ->
                    val currentState = _uiState.value

                    // Decide whether to update the actual playback queue.
                    // We update if the queue is empty, or if it's a single-item queue (likely from restoration)
                    // and this playlist contains that song, so we can "expand" the queue.
                    val isRestoredQueue = currentState.queue.size <= 1 && !currentState.isCustomQueue
                    val isCurrentSongInThisPlaylist = songs.any { it.id == currentState.currentSong?.id }
                    val shouldUpdateQueue = currentState.queue.isEmpty() || (isRestoredQueue && isCurrentSongInThisPlaylist)

                    var newQueue = if (shouldUpdateQueue) songs else currentState.queue

                    // Apply shuffle if we are expanding/updating the queue and shuffle is on
                    if (shouldUpdateQueue && currentState.isShuffleEnabled && newQueue.size > 1) {
                        val currentSong = currentState.currentSong ?: newQueue.first()
                        val others = newQueue.filter { it.id != currentSong.id }.shuffled()
                        newQueue = listOf(currentSong) + others
                    }

                    _uiState.value = currentState.copy(
                        songs = songs,
                        queue = newQueue,
                        isLoading = false,
                        currentPlaylistId = playlistId,
                        currentPlaylist = playlist,
                        currentSong = currentState.currentSong ?: songs.firstOrNull()
                    )

                    // If we expanded the queue and the player are already active, sync the new items to it
                    if (shouldUpdateQueue) {
                        clearAfterQueuePreview()
                        mediaController?.let { controller ->
                            val currentSong = _uiState.value.currentSong
                            if (currentSong != null && controller.mediaItemCount <= 1) {
                                if (controller.isPlaying) {
                                    playSong(currentSong, controller.currentPosition)
                                } else {
                                    // Expand the queue without starting playback
                                    val index = newQueue.indexOfFirst { it.id == currentSong.id }
                                    if (index >= 0) {
                                        val position = if (controller.mediaItemCount == 0) savedResumePosition else controller.currentPosition
                                        savedResumePosition = 0L
                                        controller.setMediaItems(newQueue.map(Song::toQueueMediaItem), index, position)
                                        controller.playWhenReady = false
                                        controller.prepare()
                                        persistQueue(newQueue)
                                        refreshQueueFromPlayer()
                                    }
                                }
                            }
                        }
                    }

                    // Update playlist metadata if missing (fallback from song data)
                    if (playlist != null && (playlist.previewCovers.isEmpty() || playlist.songCount == 0)) {
                        val previewCovers = songs.take(4).map { it.coverUrl }.filter { it.isNotBlank() }
                        val updatedPlaylist = playlist.copy(
                            previewCovers = playlist.previewCovers.ifEmpty { previewCovers },
                            songCount = if (playlist.songCount == 0) songs.size else playlist.songCount
                        )
                        viewModelScope.launch {
                            playlistCatalog.updatePlaylist(updatedPlaylist)
                            loadAvailablePlaylists()
                        }
                    }
                },
                onFailure = { error ->
                    _uiState.value = _uiState.value.copy(
                        isLoading = false,
                        error = error.message ?: "Failed to load playlist"
                    )
                }
            )
        }
    }

    /**
     * Play a specific song
     */
    fun playSong(
        song: Song,
        startPosition: Long = 0L,
        queueOverride: List<Song>? = null
    ) {
        // An explicit play wins over the cold-start queue restore
        queueRestoreJob?.cancel()
        clearAfterQueuePreview()

        // Cancel any in-progress crossfade and restore volume
        crossfadeJob?.cancel()
        isCrossfading = false
        mediaController?.volume = 1f

        // Stop radio mode if active
        if (_uiState.value.isRadioMode) {
            radioPollingJob?.cancel()
            _uiState.value = _uiState.value.copy(isRadioMode = false, radioListenerCount = 0)
        }

        // Reset play-count guard so the same song can be re-counted in a new session
        playCountReported.remove(song.id)

        if (song.audioUrl.isBlank()) {
            _uiState.value = _uiState.value.copy(
                error = "No audio URL available for this song"
            )
            return
        }

        // Track recently played (ported from Twinskaraoke iOS)
        RecentlyPlayedStore.record(song)

        val resumePos = if (startPosition > 0) startPosition else 0L
        val currentDuration = _playbackProgress.value.duration.takeIf { it > 0 } ?: _uiState.value.duration
        _playbackProgress.value = PlaybackProgress(
            progress = if (resumePos > 0 && currentDuration > 0) {
                (resumePos.toFloat() / currentDuration.toFloat()).coerceIn(0f, 1f)
            } else 0f,
            currentPosition = resumePos,
            duration = song.duration.takeIf { it > 0 } ?: currentDuration
        )
        _uiState.value = _uiState.value.copy(
            currentSong = song,
            error = null
        )

        // User explicitly played a song, allow saving and save immediately
        isRestoringState = false
        savePlaybackState()

        // Source the queue from the current playlist, or fall back to the existing queue
        var queueSongs = queueOverride ?: if (!_uiState.value.isCustomQueue && _uiState.value.songs.isNotEmpty()) {
            _uiState.value.songs
        } else {
            _uiState.value.queue
        }
        if (queueSongs.isEmpty()) queueSongs = listOf(song)

        var songIndex = queueSongs.indexOfFirst { it.id == song.id }

        // Song not in current list — try allSongs
        if (songIndex < 0 && _uiState.value.allSongs.isNotEmpty()) {
            queueSongs = _uiState.value.allSongs
            songIndex = queueSongs.indexOfFirst { it.id == song.id }
            if (songIndex >= 0) {
                _uiState.value = _uiState.value.copy(currentPlaylistId = null, isCustomQueue = false)
            }
        }

        // Still not found — play just this song as a single-item queue
        if (songIndex < 0) {
            queueSongs = listOf(song)
            songIndex = 0
        }

        // Update the UI state with the base queue.
        // If shuffle is ON, refreshQueueFromPlayer() will soon override this with the shuffled order.
        _uiState.value = _uiState.value.copy(queue = queueSongs)
        persistQueue(queueSongs)

        val controller = mediaController ?: return

        // Sync shuffle mode to the controller before setting items
        controller.shuffleModeEnabled = _uiState.value.isShuffleEnabled

        // Optimization: If the controller already has the same items in the same
        // order, just seek. A shuffled queue usually has a different order even
        // when the first song happens to match.
        val sameQueueOrder = controller.mediaItemCount == queueSongs.size &&
            queueSongs.indices.all { i -> controller.getMediaItemAt(i).mediaId == queueSongs[i].id }
        if (sameQueueOrder && songIndex >= 0 && songIndex < controller.mediaItemCount) {
            val currentItem = controller.getMediaItemAt(songIndex)
            if (currentItem.mediaId == song.id) {
                controller.seekTo(songIndex, resumePos)
                controller.play()
                refreshQueueFromPlayer()
                return
            }
        }

        val mediaItems = queueSongs.map(Song::toQueueMediaItem)

        // Set the queue and start at the selected song, resuming from saved position
        controller.setMediaItems(mediaItems, songIndex, resumePos)
        controller.prepare()
        controller.play()
    }

    /**
     * Jump to an existing item in the current player queue without rebuilding
     * the queue or changing the shuffle order.
     */
    fun playQueueSong(songId: String) {
        val controller = mediaController
        val song = _uiState.value.queue.find { it.id == songId }
        val index = controller?.let { c ->
            (0 until c.mediaItemCount).firstOrNull { c.getMediaItemAt(it).mediaId == songId }
        }
        if (controller == null || song == null || index == null) {
            playSongById(songId)
            return
        }
        queueRestoreJob?.cancel()
        playCountReported.remove(song.id)
        RecentlyPlayedStore.record(song)
        controller.seekTo(index, 0L)
        controller.play()
    }

    /**
     * Play song by ID, searching in queue, current playlist, and all songs
     */
    fun playSongById(songId: String) {
        val song = _uiState.value.queue.find { it.id == songId }
            ?: _uiState.value.songs.find { it.id == songId }
            ?: _uiState.value.allSongs.find { it.id == songId }

        song?.let {
            // If it's not in the current playlist but in songs, it might be a playlist play
            if (_uiState.value.queue.none { s -> s.id == songId } && _uiState.value.songs.any { s -> s.id == songId }) {
                _uiState.value = _uiState.value.copy(isCustomQueue = false)
            }
            playSong(it)
        }
    }

    /**
     * Toggle play/pause
     */
    /** Pause playback if currently playing (e.g. when a fullscreen video takes over audio). */
    fun pausePlayback() {
        mediaController?.let { if (it.isPlaying) it.pause() }
    }

    fun togglePlayPause() {
        // Cold-start queue restore still running — finish it first so the right queue plays
        queueRestoreJob?.takeIf { it.isActive }?.let { job ->
            viewModelScope.launch {
                job.join()
                togglePlayPause()
            }
            return
        }
        val controller = mediaController ?: return
        if (controller.isPlaying) {
            controller.pause()
        } else {
            // In radio mode, just resume or restart the stream
            if (_uiState.value.isRadioMode) {
                if (controller.playbackState == Player.STATE_IDLE || controller.mediaItemCount == 0) {
                    playRadio()
                } else {
                    controller.play()
                }
                return
            }

            val currentSong = _uiState.value.currentSong
            // Check if player has the correct song loaded
            val playerMediaId = controller.currentMediaItem?.mediaId
            val needsReload = currentSong != null && (
                controller.playbackState == Player.STATE_IDLE ||
                controller.mediaItemCount == 0 ||
                playerMediaId != currentSong.id
            )

            if (needsReload && currentSong != null) {
                // Resume from saved position if available
                val resumePos = savedResumePosition
                savedResumePosition = 0L  // Consume the saved position
                playSong(currentSong, startPosition = resumePos)
            } else {
                controller.play()
            }
        }
    }

    /**
     * Play previous song
     */
    fun playPrevious() {
        val controller = mediaController ?: return

        // Queue lost (service restarted) — reload the playlist and navigate
        if (controller.mediaItemCount == 0) {
            reloadQueueThenNavigate(forward = false)
            return
        }

        // If more than 3 seconds into the song, restart it
        if (controller.currentPosition > 3000) {
            controller.seekTo(0)
            return
        }

        // Use the player's built-in previous functionality
        if (controller.hasPreviousMediaItem()) {
            controller.seekToPreviousMediaItem()
        } else if (_uiState.value.repeatMode == RepeatMode.ALL && controller.mediaItemCount > 0) {
            controller.seekTo(controller.mediaItemCount - 1, 0L)
        }
    }

    /**
     * Play next song
     */
    fun playNext(wrapAround: Boolean = false) {
        val controller = mediaController ?: return

        // Queue lost (service restarted) — reload the playlist and navigate
        if (controller.mediaItemCount == 0) {
            reloadQueueThenNavigate(forward = true)
            return
        }

        // Use the player's built-in next functionality
        if (controller.hasNextMediaItem()) {
            controller.seekToNextMediaItem()
        } else if (wrapAround && controller.mediaItemCount > 0) {
            controller.seekTo(0, 0L)
        } else if (_uiState.value.isCustomQueue) {
            // Custom queue (downloads / user playlist / explore) — wrap to start or stop,
            // do NOT pull songs from across all playlists into the queue.
            if (controller.mediaItemCount > 0) {
                controller.seekTo(0, 0L)
                if (!SettingsRepository.autoPlay.value) controller.pause()
            } else {
                controller.pause()
            }
        } else if (SettingsRepository.autoPlay.value) {
            // Queue ended — autoplay random songs from across all playlists
            playRandomSongFromAllPlaylists()
        } else {
            // Autoplay disabled — stop at end of queue
            controller.pause()
        }
    }

    /**
     * Reload the correct song list into the controller, then skip forward or backward.
     * Called when mediaItemCount == 0 (service was restarted and queue is gone).
     *
     * Two contexts are possible:
     *  - Setlist mode:  last_playlist_id is a real ID → reload that playlist
     *  - Search mode:   last_playlist_id is null (cleared by playSongFromAllSongs) → reload allSongs
     */
    private fun reloadQueueThenNavigate(forward: Boolean) {
        viewModelScope.launch {
            val currentSong = _uiState.value.currentSong ?: return@launch

            // Fast path: cached songs already contain the current song
            val cachedSongs = _uiState.value.queue.ifEmpty { _uiState.value.songs }
            val songs: List<Song> = if (cachedSongs.any { it.id == currentSong.id }) {
                cachedSongs
            } else {
                // Prefs are only written during real playback so they're always reliable
                val savedPlaylistId = prefs.getString("last_playlist_id", null)
                    ?.takeIf { it.isNotEmpty() }
                    ?: _uiState.value.currentPlaylistId?.takeIf { it.isNotEmpty() }

                if (savedPlaylistId != null) {
                    // Setlist mode — reload that specific playlist
                    val freshSongs = repository.getPlaylistSongs(savedPlaylistId).getOrNull()
                        ?: return@launch
                    _uiState.value = _uiState.value.copy(songs = freshSongs, queue = freshSongs)
                    freshSongs
                } else {
                    // Search/allSongs mode — reload all songs
                    val loaded = if (_uiState.value.allSongsLoaded && _uiState.value.allSongs.isNotEmpty()) {
                        _uiState.value.allSongs
                    } else {
                        (repository.getAllSongs().getOrNull() ?: emptyList()).also { all ->
                            _uiState.value = _uiState.value.copy(allSongs = all, allSongsLoaded = true, queue = all)
                        }
                    }
                    loaded
                }
            }

            val currentIndex = songs.indexOfFirst { it.id == currentSong.id }
            if (currentIndex == -1) return@launch  // Song genuinely not found — don't play the wrong thing

            val targetIndex = when {
                forward -> if (currentIndex + 1 < songs.size) currentIndex + 1 else 0
                currentIndex > 0 -> currentIndex - 1
                else -> 0
            }
            playSong(songs[targetIndex])
        }
    }

    /**
     * Play a random song from all playlists with shuffle enabled
     */
    fun playRandomSong() {
        // Enable shuffle mode
        mediaController?.let { controller ->
            if (!controller.shuffleModeEnabled) {
                _uiState.value = _uiState.value.copy(isShuffleEnabled = true)
                controller.shuffleModeEnabled = true
                prefs.edit().putBoolean("shuffle_enabled", true).apply()
            }
        }
        playRandomSongFromAllPlaylists()
    }

    /**
     * Play a random song from all available playlists (autoplay when queue ends)
     */
    private fun playRandomSongFromAllPlaylists() {
        viewModelScope.launch {
            // Ensure all songs are loaded first
            if (!_uiState.value.allSongsLoaded && !_uiState.value.isLoadingAllSongs) {
                loadAllSongsAndPlayRandom()
            } else if (_uiState.value.allSongsLoaded) {
                pickAndPlayRandomSong()
            } else {
                // Songs are currently loading, wait for them
                waitForSongsAndPlayRandom()
            }
        }
    }

    private suspend fun loadAllSongsAndPlayRandom() {
        _uiState.value = _uiState.value.copy(isLoadingAllSongs = true)

        val allSongs = repository.getAllSongs().getOrNull() ?: emptyList()
        if (allSongs.isEmpty()) {
            _uiState.value = _uiState.value.copy(isLoadingAllSongs = false)
            return
        }

        val playlistsCount = _uiState.value.availablePlaylists.size
        songCache.cacheSongs(allSongs, playlistsCount)

        _uiState.value = _uiState.value.copy(
            allSongs = allSongs,
            isLoadingAllSongs = false,
            allSongsLoaded = true
        )

        pickAndPlayRandomSong()
    }

    private suspend fun waitForSongsAndPlayRandom() {
        // Wait for songs to finish loading (check every 100ms, max 10 seconds)
        var attempts = 0
        while (_uiState.value.isLoadingAllSongs && attempts < 100) {
            delay(100)
            attempts++
        }
        if (_uiState.value.allSongsLoaded) {
            pickAndPlayRandomSong()
        }
    }

    private fun pickAndPlayRandomSong() {
        val allSongs = _uiState.value.allSongs
        if (allSongs.isEmpty()) return

        // Exclude the current song to avoid immediate repeat
        val currentSongId = _uiState.value.currentSong?.id
        val availableSongs = if (currentSongId != null) {
            allSongs.filter { it.id != currentSongId }
        } else {
            allSongs
        }

        if (availableSongs.isEmpty()) return

        val randomSong = availableSongs.random()
        // Set queue to allSongs so playSong() can find the song and build the full queue
        _uiState.value = _uiState.value.copy(queue = allSongs, currentPlaylistId = null, isCustomQueue = false)
        playSong(randomSong)
    }

    /**
     * Seek to position (0.0 to 1.0)
     */
    fun seekTo(progress: Float) {
        val controller = mediaController ?: return
        val duration = controller.duration
        if (duration > 0) {
            val position = (progress * duration).toLong()
            controller.seekTo(position)
            _playbackProgress.value = PlaybackProgress(
                progress = progress.coerceIn(0f, 1f),
                currentPosition = position,
                duration = duration
            )
        }
    }

    /**
     * Toggle shuffle mode
     */
    fun toggleShuffle() {
        val controller = mediaController ?: return
        val newShuffle = !controller.shuffleModeEnabled
        // Update UI state FIRST so the onShuffleModeEnabledChanged listener
        // doesn't mistake this for a service restart and revert it
        _uiState.value = _uiState.value.copy(isShuffleEnabled = newShuffle)
        controller.shuffleModeEnabled = newShuffle
        prefs.edit().putBoolean("shuffle_enabled", newShuffle).apply()
    }

    /**
     * Cycle through repeat modes: OFF -> ALL -> ONE -> OFF
     */
    fun cycleRepeatMode() {
        val controller = mediaController ?: return
        val newMode = when (_uiState.value.repeatMode) {
            RepeatMode.OFF -> RepeatMode.ALL
            RepeatMode.ALL -> RepeatMode.ONE
            RepeatMode.ONE -> RepeatMode.OFF
        }
        _uiState.value = _uiState.value.copy(repeatMode = newMode)

        // Persist so repeat mode survives service/app restarts
        prefs.edit().putString("repeat_mode", newMode.name).apply()

        controller.repeatMode = when (newMode) {
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
        }
    }

    /**
     * Clear error
     */
    fun clearError() {
        _uiState.value = _uiState.value.copy(error = null)
    }

    /**
     * Load available playlists.
     * Merges the official setlists API results with the local catalog
     * so older playlists (not returned by API) are preserved.
     */
    fun loadAvailablePlaylists() {
        viewModelScope.launch {
            try {
                // Always start from the local catalog (has all 78+ playlists)
                val local = playlistCatalog.getPlaylists()

                val result = api.fetchOfficialSetlists()
                result.fold(
                    onSuccess = { apiPlaylists ->
                        // Merge: API playlists take priority, then local ones not in API
                        val apiIds = apiPlaylists.map { it.id }.toSet()
                        val merged = apiPlaylists + local.filter { it.id !in apiIds }
                        playlistCatalog.replacePlaylists(merged)
                        _uiState.value = _uiState.value.copy(availablePlaylists = merged)
                    },
                    onFailure = {
                        _uiState.value = _uiState.value.copy(availablePlaylists = local)
                    }
                )
            } catch (e: Exception) {
                val cached = playlistCatalog.getPlaylists()
                _uiState.value = _uiState.value.copy(availablePlaylists = cached)
            }
        }
    }

    /**
     * Load artists from the API
     */
    fun loadArtists() {
        if (_uiState.value.apiArtists.isNotEmpty() || _uiState.value.isLoadingArtists) return

        viewModelScope.launch {
            _uiState.value = _uiState.value.copy(isLoadingArtists = true)
            try {
                api.fetchArtists().fold(
                    onSuccess = { artists ->
                        _uiState.value = _uiState.value.copy(
                            apiArtists = artists,
                            isLoadingArtists = false
                        )
                    },
                    onFailure = {
                        _uiState.value = _uiState.value.copy(isLoadingArtists = false)
                    }
                )
            } catch (e: Exception) {
                _uiState.value = _uiState.value.copy(isLoadingArtists = false)
            }
        }
    }

    /**
     * Force refresh a specific playlist's data from the API
     */
    fun forceRefreshPlaylist(playlistId: String) {
        viewModelScope.launch {
            val playlist = _uiState.value.availablePlaylists.find { it.id == playlistId } ?: return@launch

            api.fetchPlaylistInfo(playlistId).fold(
                onSuccess = { info ->
                    val updatedPlaylist = playlist.copy(
                        title = info.name.ifEmpty { playlist.title },
                        coverUrl = info.coverUrl.ifEmpty { playlist.coverUrl },
                        previewCovers = info.previewCovers.ifEmpty { playlist.previewCovers },
                        songCount = if (info.songCount > 0) info.songCount else playlist.songCount
                    )
                    playlistCatalog.updatePlaylist(updatedPlaylist)

                    // Refresh UI
                    val refreshedPlaylists = playlistCatalog.getPlaylists()
                    _uiState.value = _uiState.value.copy(availablePlaylists = refreshedPlaylists)
                },
                onFailure = { error ->
                    _uiState.value = _uiState.value.copy(
                        error = "Failed to refresh playlist: ${error.message}"
                    )
                }
            )
        }
    }

    /**
     * Add a new playlist to the catalog by ID (fetches name from API)
     */
    fun addPlaylistById(id: String) {
        viewModelScope.launch {
            if (playlistCatalog.hasPlaylist(id)) {
                _uiState.value = _uiState.value.copy(error = "Playlist already exists")
                return@launch
            }

            api.fetchPlaylistInfo(id).fold(
                onSuccess = { info ->
                    val playlist = Playlist(
                        id = info.id,
                        title = info.name,
                        description = "",
                        coverUrl = info.coverUrl,
                        previewCovers = info.previewCovers,
                        songCount = info.songCount
                    )
                    if (playlistCatalog.addPlaylist(playlist)) {
                        loadAvailablePlaylists()
                    }
                },
                onFailure = { error ->
                    _uiState.value = _uiState.value.copy(
                        error = "Failed to fetch playlist: ${error.message}"
                    )
                }
            )
        }
    }

    /**
     * Add a new playlist to the catalog with manual details
     */
    fun addPlaylist(id: String, name: String, description: String = "", coverUrl: String = "") {
        viewModelScope.launch {
            val playlist = Playlist(
                id = id,
                title = name,
                description = description,
                coverUrl = coverUrl
            )
            if (playlistCatalog.addPlaylist(playlist)) {
                loadAvailablePlaylists()
            }
        }
    }

    /**
     * Remove a playlist from the catalog
     */
    fun removePlaylist(playlistId: String) {
        viewModelScope.launch {
            if (playlistCatalog.removePlaylist(playlistId)) {
                loadAvailablePlaylists()
            }
        }
    }

    /**
     * Select and load a playlist
     */
    fun selectPlaylist(playlist: Playlist) {
        _uiState.value = _uiState.value.copy(currentPlaylist = playlist)
        loadPlaylist(playlist.id)
    }

    /**
     * Load all songs from all playlists for search functionality
     * Uses cache if available, otherwise parallel API loading
     */
    fun loadAllSongs() {
        if (_uiState.value.isLoadingAllSongs) {
            return
        }

        viewModelScope.launch {
            val playlists = _uiState.value.availablePlaylists

            // Try cache first (only if playlists are loaded so we can check staleness)
            if (_uiState.value.allSongsLoaded && !songCache.isCacheStale(playlists.size)) {
                return@launch
            }

            _uiState.value = _uiState.value.copy(isLoadingAllSongs = true)

            if (songCache.isSetupComplete() && !songCache.isCacheStale(playlists.size)) {
                val cachedSongs = songCache.getCachedSongs()
                if (cachedSongs.isNotEmpty()) {
                    _uiState.value = _uiState.value.copy(
                        allSongs = cachedSongs,
                        isLoadingAllSongs = false,
                        allSongsLoaded = true
                    )
                    return@launch
                }
            }

            // Fetch every song server-side in one call
            val allSongs = repository.getAllSongs().getOrNull() ?: emptyList()
            if (allSongs.isEmpty()) {
                _uiState.value = _uiState.value.copy(isLoadingAllSongs = false)
                return@launch
            }

            // Cache for next time (use playlist count for staleness detection)
            songCache.cacheSongs(allSongs, _uiState.value.availablePlaylists.size)

            _uiState.value = _uiState.value.copy(
                allSongs = allSongs,
                isLoadingAllSongs = false,
                allSongsLoaded = true
            )
        }
    }

    /**
     * Play a song from the all songs list (for search results)
     */
    fun playSongFromAllSongs(songId: String) {
        val allSongs = _uiState.value.allSongs
        val song = allSongs.find { it.id == songId }
            ?: _uiState.value.songs.find { it.id == songId }

        song?.let {
            if (allSongs.isNotEmpty() && allSongs.any { s -> s.id == songId }) {
                // Set queue to allSongs and clear currentPlaylistId so savePlaybackState()
                // records a null playlist ID — reloadQueueThenNavigate uses this as a signal
                // to reload allSongs on the next restart rather than a single wrong playlist.
                _uiState.value = _uiState.value.copy(queue = allSongs, currentPlaylistId = null, isCustomQueue = false)
            }
            playSong(it)
        }
    }

    /**
     * Play a song with a custom queue (for external playlists like Explore, downloads, user playlists).
     * Marks queue as custom so end-of-queue won't autoplay random songs from all playlists.
     */
    fun playSongWithQueue(
        song: Song,
        queue: List<Song>,
        keepPlaylistId: Boolean = false,
        customQueue: Boolean = true
    ) {
        _uiState.value = _uiState.value.copy(
            queue = queue,
            currentPlaylistId = if (keepPlaylistId) _uiState.value.currentPlaylistId else null,
            isCustomQueue = customQueue
        )
        playSong(song, queueOverride = queue)
    }

    /**
     * Get the catalog file path for manual editing
     */
    fun getPlaylistCatalogPath(): String = playlistCatalog.getFilePath()

    /**
     * Set a sleep timer for the given number of minutes.
     * Playback will pause when the timer expires.
     */
    fun setSleepTimer(minutes: Int) {
        cancelSleepTimer()
        val endTime = System.currentTimeMillis() + minutes * 60_000L
        _uiState.value = _uiState.value.copy(
            sleepTimerEndTimeMs = endTime,
            sleepTimerRemainingMs = minutes * 60_000L,
            sleepTimerEndOfSong = false
        )
        sleepTimerJob = viewModelScope.launch {
            while (isActive) {
                val remaining = endTime - System.currentTimeMillis()
                if (remaining <= 0) {
                    mediaController?.pause()
                    _uiState.value = _uiState.value.copy(
                        sleepTimerEndTimeMs = null,
                        sleepTimerRemainingMs = 0L
                    )
                    break
                }
                _uiState.value = _uiState.value.copy(sleepTimerRemainingMs = remaining)
                delay(1000L)
            }
        }
    }

    /**
     * Cancel the active sleep timer.
     */
    fun cancelSleepTimer() {
        sleepTimerJob?.cancel()
        sleepTimerJob = null
        _uiState.value = _uiState.value.copy(
            sleepTimerEndTimeMs = null,
            sleepTimerRemainingMs = 0L,
            sleepTimerEndOfSong = false
        )
    }

    /**
     * Set the sleep timer to pause at the end of the current song.
     */
    fun setSleepTimerEndOfSong() {
        cancelSleepTimer()
        _uiState.value = _uiState.value.copy(
            sleepTimerEndOfSong = true
        )
    }

    /**
     * Start playing the live radio stream.
     * Fetches current state from the API and begins streaming.
     */
    fun playRadio() {
        viewModelScope.launch {
            // Fetch current radio state first
            radioApi.fetchCurrentState().fold(
                onSuccess = { state ->
                    val currentRadioSong = state.current?.toSong()
                    radioCatalogSong = state.current?.toCatalogSong()

                    _playbackProgress.value = PlaybackProgress()
                    _uiState.value = _uiState.value.copy(
                        isRadioMode = true,
                        radioListenerCount = state.listenerCount,
                        currentSong = currentRadioSong ?: _uiState.value.currentSong,
                        queue = emptyList(),
                        currentPlaylistId = null,
                        duration = 0L
                    )

                    // Play the stream
                    val controller = mediaController ?: return@fold
                    val metadata = MediaMetadata.Builder()
                        .setTitle(currentRadioSong?.title ?: "Neuro Radio")
                        .setArtist(currentRadioSong?.let { "${it.artist} \u2022 ${it.coverArtist}" } ?: "Live")
                        .setAlbumTitle("Neuro 21 Station \u2022 LIVE")
                        .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                        .setIsBrowsable(false)
                        .setIsPlayable(true)
                        .apply {
                            currentRadioSong?.coverUrl?.let { url ->
                                setArtworkUri(android.net.Uri.parse(url))
                            }
                        }
                        .build()

                    val mediaItem = MediaItem.Builder()
                        .setUri(RadioApi.STREAM_URL)
                        .setMediaId("radio_live")
                        .setMediaMetadata(metadata)
                        .setLiveConfiguration(
                            MediaItem.LiveConfiguration.Builder().build()
                        )
                        .build()

                    controller.setMediaItem(mediaItem)
                    controller.prepare()
                    controller.play()

                    // Start polling for metadata updates
                    startRadioPolling()
                },
                onFailure = { error ->
                    _uiState.value = _uiState.value.copy(
                        error = "Failed to connect to radio: ${error.message}"
                    )
                }
            )
        }
    }

    /**
     * The song to favorite / download / add to a playlist for [song]. Radio now-playing
     * entries carry a "radio_" id and the live stream URL, so map them back to the real
     * catalog song — otherwise the saved entry would just play the radio stream.
     */
    fun catalogSongFor(song: Song): Song {
        if (!song.id.startsWith("radio_")) return song
        val realId = song.id.removePrefix("radio_")
        return _uiState.value.allSongs.firstOrNull { it.id == realId }
            ?: radioCatalogSong?.takeIf { it.id == realId }
            ?: song.copy(id = realId, audioUrl = "")
    }

    /**
     * Stop the live radio stream and exit radio mode.
     */
    fun stopRadio() {
        radioPollingJob?.cancel()
        radioPollingJob = null
        mediaController?.stop()
        _uiState.value = _uiState.value.copy(
            isRadioMode = false,
            radioListenerCount = 0,
            isPlaying = false
        )
    }

    private fun startRadioPolling() {
        radioPollingJob?.cancel()
        radioPollingJob = viewModelScope.launch {
            while (isActive && _uiState.value.isRadioMode) {
                radioApi.fetchCurrentState().onSuccess { state ->
                    if (!_uiState.value.isRadioMode) return@onSuccess
                    val newSong = state.current?.toSong()
                    val currentId = _uiState.value.currentSong?.id
                    _uiState.value = _uiState.value.copy(
                        radioListenerCount = state.listenerCount
                    )
                    // Update song info if it changed
                    if (newSong != null && newSong.id != currentId) {
                        radioCatalogSong = state.current?.toCatalogSong()
                        _uiState.value = _uiState.value.copy(currentSong = newSong)
                        // Push metadata to the player so notification + Bluetooth/car display update.
                        // Replacing the media item with the same stream URI updates metadata
                        // without interrupting playback.
                        val controller = mediaController
                        if (controller != null && controller.mediaItemCount > 0) {
                            val newMetadata = MediaMetadata.Builder()
                                .setTitle(newSong.title)
                                .setArtist("${newSong.artist} • ${newSong.coverArtist}")
                                .setAlbumTitle("Neuro 21 Station • LIVE")
                                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                                .setIsBrowsable(false)
                                .setIsPlayable(true)
                                .apply {
                                    newSong.coverUrl.takeIf { it.isNotBlank() }?.let { url ->
                                        setArtworkUri(android.net.Uri.parse(url))
                                    }
                                }
                                .build()
                            val updatedItem = controller.currentMediaItem
                                ?.buildUpon()
                                ?.setMediaMetadata(newMetadata)
                                ?.build()
                            if (updatedItem != null) {
                                try {
                                    controller.replaceMediaItem(controller.currentMediaItemIndex, updatedItem)
                                } catch (_: Exception) {
                                    // replaceMediaItem unsupported on older Media3 — fall back silently
                                }
                            }
                        }
                    }
                }
                delay(15_000L)
            }
        }
    }

    override fun onCleared() {
        super.onCleared()
        // Save state before cleanup so it persists across app restarts
        isRestoringState = false  // Ensure save isn't blocked
        savePlaybackState(synchronous = true)
        isCleared = true
        stopProgressUpdates()
        crossfadeJob?.cancel()
        sleepTimerJob?.cancel()
        radioPollingJob?.cancel()
        playerListener?.let { mediaController?.removeListener(it) }
        playerListener = null
        controllerFuture?.let { MediaController.releaseFuture(it) }
        mediaController = null
    }
}
