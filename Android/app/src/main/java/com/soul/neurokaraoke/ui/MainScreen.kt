package com.soul.neurokaraoke.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.rememberModalBottomSheetState
import com.soul.neurokaraoke.ui.components.UsernameLoginDialog
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import com.soul.neurokaraoke.navigation.NavGraph
import com.soul.neurokaraoke.navigation.Screen
import com.soul.neurokaraoke.ui.components.AddToPlaylistSheet
import com.soul.neurokaraoke.ui.components.BottomNavBar
import com.soul.neurokaraoke.ui.components.LocalQueueActions
import com.soul.neurokaraoke.ui.components.MiniPlayer
import com.soul.neurokaraoke.ui.components.QueueActions
import com.soul.neurokaraoke.ui.components.NeuroTopBar
import com.soul.neurokaraoke.ui.components.PairCarDialog
import com.soul.neurokaraoke.data.model.Song
import com.soul.neurokaraoke.data.repository.FavoritesRepository
import com.soul.neurokaraoke.data.repository.UserPlaylistRepository
import com.soul.neurokaraoke.ui.screens.player.PlayerScreen
import com.soul.neurokaraoke.ui.theme.CinematicBackground
import com.soul.neurokaraoke.viewmodel.AuthViewModel
import com.soul.neurokaraoke.viewmodel.DownloadViewModel
import com.soul.neurokaraoke.viewmodel.PlayerViewModel
import kotlinx.coroutines.launch
import android.util.Log

private const val FALLBACK_PLAYLIST_ID = "359bc793-0b63-4b89-b0ea-c3a4d068decc"

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(
    playerViewModel: PlayerViewModel = viewModel(),
    authViewModel: AuthViewModel = viewModel(),
    downloadViewModel: DownloadViewModel = viewModel()
) {
    val navController = rememberNavController()
    val scope = rememberCoroutineScope()
    val context = androidx.compose.ui.platform.LocalContext.current

    val navBackStackEntry by navController.currentBackStackEntryAsState()
    val currentRoute = navBackStackEntry?.destination?.route

    val playerState by playerViewModel.uiState.collectAsStateWithLifecycle()
    val authState by authViewModel.uiState.collectAsStateWithLifecycle()
    val downloadedSongs by downloadViewModel.downloads.collectAsStateWithLifecycle()
    val downloadProgress by downloadViewModel.downloadProgress.collectAsStateWithLifecycle()
    var showFullPlayer by remember { mutableStateOf(false) }
    var showPairCarDialog by remember { mutableStateOf(false) }
    var showUsernameLogin by remember { mutableStateOf(false) }

    val playerSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var songToAddToPlaylist by remember { mutableStateOf<Song?>(null) }
    val userPlaylistRepository = remember { UserPlaylistRepository(context) }
    val favoritesRepository = remember { FavoritesRepository(context) }
    val favoriteSongs by favoritesRepository.favorites.collectAsStateWithLifecycle()
    val isRefreshingFavorites by favoritesRepository.isSyncing.collectAsStateWithLifecycle()
    val isSyncingPlaylists by userPlaylistRepository.isSyncing.collectAsStateWithLifecycle()

    // Sync favorites and playlists when user logs in
    LaunchedEffect(authState.isLoggedIn) {
        val token = authViewModel.getAccessToken()
        if (authState.isLoggedIn && token != null) {
            Log.d("MainScreen", "User logged in, syncing favorites and playlists...")
            favoritesRepository.syncFromServer(token)
            userPlaylistRepository.syncFromServer(token)
        }
    }

    // Re-sync on app resume so changes made on other devices show up (issue #25).
    val lifecycleOwner = androidx.compose.ui.platform.LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                val token = authViewModel.getAccessToken()
                if (authState.isLoggedIn && token != null) {
                    scope.launch {
                        favoritesRepository.syncFromServer(token)
                        userPlaylistRepository.syncFromServer(token)
                    }
                }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // Load first available playlist on first launch
    LaunchedEffect(playerState.availablePlaylists.isNotEmpty()) {
        if (playerState.currentPlaylistId == null && playerState.availablePlaylists.isNotEmpty()) {
            val playlistId = playerState.availablePlaylists.firstOrNull()?.id ?: FALLBACK_PLAYLIST_ID
            playerViewModel.loadPlaylist(playlistId)
        }
    }

    Scaffold(
        topBar = {
            NeuroTopBar(
                isLoggedIn = authState.isLoggedIn,
                avatarUrl = authState.user?.avatarUrl,
                onProfileClick = {
                    if (authState.isLoggedIn) context.startActivity(authViewModel.getSignInIntent())
                    else showUsernameLogin = true
                },
                onPairCar = { showPairCarDialog = true },
                onSignOut = { authViewModel.logout() }
            )
        },
        bottomBar = {
            Column {
                // Mini player floats above the nav bar
                MiniPlayer(
                    currentSong = playerState.currentSong,
                    isPlaying = playerState.isPlaying,
                    playbackProgressFlow = playerViewModel.playbackProgress,
                    onPlayPauseClick = { playerViewModel.togglePlayPause() },
                    onPreviousClick = { playerViewModel.playPrevious() },
                    onNextClick = { playerViewModel.playNext() },
                    onExpandClick = { showFullPlayer = true },
                    sleepTimerActive = playerState.sleepTimerEndTimeMs != null || playerState.sleepTimerEndOfSong,
                    isRadioMode = playerState.isRadioMode,
                    onRadioStopClick = { playerViewModel.stopRadio() }
                )

                // Bottom navigation bar
                BottomNavBar(
                    currentRoute = currentRoute,
                    onNavigate = { screen ->
                        navController.navigate(screen.route) {
                            popUpTo(Screen.Home.route) { saveState = true }
                            launchSingleTop = true
                            restoreState = true
                        }
                    }
                )
            }
        },
        containerColor = MaterialTheme.colorScheme.background
    ) { paddingValues ->
        CinematicBackground(
            modifier = Modifier.padding(paddingValues)
        ) {
            CompositionLocalProvider(
                LocalQueueActions provides QueueActions(
                    playNow = { song -> playerViewModel.playNowFromMenu(song) },
                    playNext = { song -> playerViewModel.playNextFromMenu(song) },
                    addToQueue = { song -> playerViewModel.addToQueueFromMenu(song) }
                )
            ) {
            NavGraph(
                navController = navController,
                songs = playerState.songs,
                allSongs = playerState.allSongs,
                isLoadingAllSongs = playerState.isLoadingAllSongs,
                playlists = playerState.availablePlaylists,
                currentPlaylistId = playerState.currentPlaylistId,
                isLoading = playerState.isLoading,
                favoriteSongs = favoriteSongs,
                currentSong = playerState.currentSong,
                onSongClick = { songId -> playerViewModel.playSongById(songId) },
                onSearchSongClick = { songId -> playerViewModel.playSongFromAllSongs(songId) },
                onPlaySongWithQueue = { song, queue -> playerViewModel.playSongWithQueue(song, queue) },
                onPlaylistSelect = { playlist -> playerViewModel.selectPlaylist(playlist) },
                onExpandPlayer = { showFullPlayer = true },
                onLoadAllSongs = { playerViewModel.loadAllSongs() },
                apiArtists = playerState.apiArtists,
                isLoadingArtists = playerState.isLoadingArtists,
                onLoadArtists = { playerViewModel.loadArtists() },
                onPlayClick = {
                    playerState.songs.firstOrNull()?.let { song ->
                        playerViewModel.playSongById(song.id)
                    }
                },
                onShuffleClick = {
                    val shuffled = playerState.songs.shuffled()
                    shuffled.firstOrNull()?.let {
                        playerViewModel.playSongWithQueue(it, shuffled, keepPlaylistId = true, customQueue = false)
                    }
                },
                downloadedSongs = downloadedSongs,
                downloadProgress = downloadProgress,
                downloadTotalSize = downloadViewModel.getTotalSizeFormatted(),
                onDownloadSong = { song -> downloadViewModel.downloadSong(song) },
                onRemoveDownload = { songId -> downloadViewModel.removeSong(songId) },
                onRemoveAllDownloads = { downloadViewModel.removeAll() },
                isDownloaded = { songId -> downloadViewModel.isDownloaded(songId) },
                onPlayDownloaded = { songId ->
                    val dlSongs = downloadedSongs.map { it.toSong() }
                    val song = dlSongs.find { it.id == songId }
                    if (song != null) { playerViewModel.playSongWithQueue(song, dlSongs) }
                },
                onPlayAllDownloads = {
                    val dlSongs = downloadedSongs.map { it.toSong() }
                    dlSongs.firstOrNull()?.let { song ->
                        playerViewModel.playSongWithQueue(song, dlSongs)
                    }
                },
                onShuffleDownloads = {
                    val shuffled = downloadedSongs.map { it.toSong() }.shuffled()
                    shuffled.firstOrNull()?.let { playerViewModel.playSongWithQueue(it, shuffled) }
                },
                userPlaylistRepository = userPlaylistRepository,
                onAddToPlaylist = { song -> songToAddToPlaylist = song },
                favoritesRepository = favoritesRepository,
                accessToken = authViewModel.getAccessToken(),
                isRefreshingFavorites = isRefreshingFavorites,
                onRefreshFavorites = {
                    val token = authViewModel.getAccessToken()
                    if (token != null) { scope.launch { favoritesRepository.syncFromServer(token) } }
                },
                isSyncingPlaylists = isSyncingPlaylists,
                onRefreshPlaylists = {
                    val token = authViewModel.getAccessToken()
                    if (token != null) { scope.launch { userPlaylistRepository.syncFromServer(token) } }
                },
                isRadioPlaying = playerState.isRadioMode && playerState.isPlaying,
                onRadioListen = { playerViewModel.playRadio() },
                onRadioStop = { playerViewModel.stopRadio() },
                authUser = authState.user,
                isLoggedIn = authState.isLoggedIn,
                onSignInClick = { context.startActivity(authViewModel.getSignInIntent()) },
                // settingsRepository is a singleton, accessed directly by SettingsScreen
            )
            }
        }
    }

    // Repair favorites saved from the radio by older builds once the catalog is available.
    // Also keyed on favorites so entries arriving after the catalog (e.g. server sync) get fixed;
    // repairFromCatalog is a no-op when nothing is missing audio.
    LaunchedEffect(playerState.allSongs, favoriteSongs) {
        favoritesRepository.repairFromCatalog(playerState.allSongs)
    }

    // Full player bottom sheet
    val currentSong = playerState.currentSong
    if (showFullPlayer && currentSong != null) {
        // Radio shows a "radio_" entry streaming the live URL; act on the real song instead
        val actionSong = remember(currentSong, playerState.allSongs) {
            playerViewModel.catalogSongFor(currentSong)
        }
        ModalBottomSheet(
            onDismissRequest = { showFullPlayer = false },
            sheetState = playerSheetState,
            dragHandle = null,
            // Fill the width on large screens so the tablet two-pane player uses
            // the full display instead of a centered ~640dp sheet.
            sheetMaxWidth = androidx.compose.ui.unit.Dp.Unspecified,
            containerColor = MaterialTheme.colorScheme.background
        ) {
            PlayerScreen(
                song = currentSong,
                isPlaying = playerState.isPlaying,
                playbackProgressFlow = playerViewModel.playbackProgress,
                duration = playerState.duration,
                isShuffleEnabled = playerState.isShuffleEnabled,
                repeatMode = playerState.repeatMode,
                upNext = playerState.upNext,
                afterQueue = playerState.afterQueue,
                onPlayPauseClick = { playerViewModel.togglePlayPause() },
                onPreviousClick = { playerViewModel.playPrevious() },
                onNextClick = { playerViewModel.playNext() },
                onSeekTo = { playerViewModel.seekTo(it) },
                onShuffleClick = { playerViewModel.toggleShuffle() },
                onRepeatClick = { playerViewModel.cycleRepeatMode() },
                onCollapseClick = { showFullPlayer = false },
                onQueueSongClick = { entry, fromAfter -> playerViewModel.tapQueueEntry(entry, fromAfter) },
                onQueueAction = { entry, action, fromAfter -> playerViewModel.queueAction(entry, action, fromAfter) },
                onQueueMove = { instanceId, toIndex, fromAfter -> playerViewModel.moveQueueEntry(instanceId, toIndex, fromAfter) },
                onAfterQueueMoveToUpNext = { instanceId, toIndex ->
                    playerViewModel.moveAfterQueueEntryToQueue(instanceId, toIndex)
                },
                onRerollAfterQueue = { playerViewModel.rerollAfterQueue() },
                isDownloaded = downloadViewModel.isDownloaded(actionSong.id),
                downloadProgress = downloadProgress[actionSong.id],
                onDownloadClick = { downloadViewModel.downloadSong(actionSong) },
                sleepTimerRemainingMs = playerState.sleepTimerRemainingMs,
                sleepTimerActive = playerState.sleepTimerEndTimeMs != null || playerState.sleepTimerEndOfSong,
                onSetSleepTimer = { minutes -> playerViewModel.setSleepTimer(minutes) },
                onCancelSleepTimer = { playerViewModel.cancelSleepTimer() },
                onSetSleepTimerEndOfSong = { playerViewModel.setSleepTimerEndOfSong() },
                isFavorite = favoriteSongs.any {
                    it.id == actionSong.id ||
                    (actionSong.audioUrl.isNotBlank() && it.audioUrl.isNotBlank() && it.audioUrl == actionSong.audioUrl)
                },
                onToggleFavorite = { favoritesRepository.toggleFavorite(actionSong, authViewModel.getAccessToken()) },
                onAddToPlaylist = { songToAddToPlaylist = actionSong },
                isRadioMode = playerState.isRadioMode,
                radioListenerCount = playerState.radioListenerCount,
                accessToken = authViewModel.getAccessToken()
            )
        }
    }

    // Add to Playlist sheet
    songToAddToPlaylist?.let { song ->
        AddToPlaylistSheet(
            song = song,
            repository = userPlaylistRepository,
            accessToken = authViewModel.getAccessToken(),
            onDismiss = { songToAddToPlaylist = null }
        )
    }

    // Pair Car dialog
    if (showPairCarDialog) {
        val jwt = authViewModel.getAccessToken()
        if (jwt != null) {
            PairCarDialog(jwt = jwt, onDismiss = { showPairCarDialog = false })
        } else {
            showPairCarDialog = false
        }
    }

    // Sign-in card (username/password + Discord), styled like the website.
    if (showUsernameLogin) {
        UsernameLoginDialog(authViewModel = authViewModel, onDismiss = { showUsernameLogin = false })
    }
}
