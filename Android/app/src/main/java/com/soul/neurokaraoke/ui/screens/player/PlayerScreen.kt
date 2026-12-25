package com.soul.neurokaraoke.ui.screens.player

import android.content.Intent
import android.net.Uri
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Brush
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.DownloadDone
import androidx.compose.material.icons.filled.DragHandle
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.Equalizer
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil.compose.AsyncImage
import com.soul.neurokaraoke.audio.EqualizerManager
import com.soul.neurokaraoke.data.api.LyricLine
import com.soul.neurokaraoke.data.LyricsCache
import com.soul.neurokaraoke.data.api.LyricsApi
import com.soul.neurokaraoke.data.api.NeuroKaraokeApi
import com.soul.neurokaraoke.data.model.Song
import com.soul.neurokaraoke.data.util.AfterQueueBuffer
import com.soul.neurokaraoke.data.util.QueueEntry
import com.soul.neurokaraoke.ui.components.AppDropdownMenu
import com.soul.neurokaraoke.ui.components.AppDropdownMenuItem
import com.soul.neurokaraoke.ui.theme.AccentDivider
import com.soul.neurokaraoke.ui.theme.NeonTheme
import com.soul.neurokaraoke.ui.theme.CyberLabelStyle
import com.soul.neurokaraoke.ui.theme.GradientText
import com.soul.neurokaraoke.ui.theme.gradientBorder
import com.soul.neurokaraoke.ui.theme.pulsingGlow
import com.soul.neurokaraoke.ui.theme.subtleBorder
import com.soul.neurokaraoke.viewmodel.AFTER_QUEUE_LIMIT
import com.soul.neurokaraoke.viewmodel.PlaybackProgress
import com.soul.neurokaraoke.viewmodel.QueueAction
import com.soul.neurokaraoke.viewmodel.RepeatMode
import androidx.compose.ui.res.stringResource
import com.soul.neurokaraoke.R
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlayerScreen(
    song: Song,
    isPlaying: Boolean,
    progress: Float = 0f,
    currentPosition: Long = 0L,
    duration: Long = 0L,
    playbackProgressFlow: StateFlow<PlaybackProgress>? = null,
    isShuffleEnabled: Boolean = false,
    repeatMode: RepeatMode = RepeatMode.OFF,
    upNext: List<QueueEntry> = emptyList(),
    afterQueue: AfterQueueBuffer? = null,
    onPlayPauseClick: () -> Unit,
    onPreviousClick: () -> Unit,
    onNextClick: () -> Unit,
    onSeekTo: (Float) -> Unit = {},
    onShuffleClick: () -> Unit = {},
    onRepeatClick: () -> Unit = {},
    onCollapseClick: () -> Unit,
    onQueueSongClick: (QueueEntry, Boolean) -> Unit = { _, _ -> },
    onQueueAction: (QueueEntry, QueueAction, Boolean) -> Unit = { _, _, _ -> },
    onQueueMove: (String, Int, Boolean) -> Unit = { _, _, _ -> },
    onAfterQueueMoveToUpNext: (String, Int) -> Unit = { _, _ -> },
    onRerollAfterQueue: () -> Unit = {},
    isDownloaded: Boolean = false,
    downloadProgress: Float? = null,
    onDownloadClick: () -> Unit = {},
    sleepTimerRemainingMs: Long = 0L,
    sleepTimerActive: Boolean = false,
    onSetSleepTimer: (Int) -> Unit = {},
    onCancelSleepTimer: () -> Unit = {},
    onSetSleepTimerEndOfSong: () -> Unit = {},
    isFavorite: Boolean = false,
    onToggleFavorite: () -> Unit = {},
    onAddToPlaylist: () -> Unit = {},
    isRadioMode: Boolean = false,
    radioListenerCount: Int = 0,
    accessToken: String? = null,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    var showLyrics by remember { mutableStateOf(false) }
    var showQueue by remember { mutableStateOf(false) }
    var showEqualizer by remember { mutableStateOf(false) }
    var showSleepTimer by remember { mutableStateOf(false) }

    val lyricsSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val queueSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val equalizerSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val sleepTimerSheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    val configuration = androidx.compose.ui.platform.LocalConfiguration.current
    val isLandscape = configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE

    // Wide landscape (tablets, foldables) uses the two-pane now-playing layout.
    val isWide = isLandscape && configuration.screenWidthDp >= 720

    if (isWide) {
        TabletNowPlaying(
            song = song,
            isPlaying = isPlaying,
            currentPosition = currentPosition,
            duration = duration,
            playbackProgressFlow = playbackProgressFlow,
            isShuffleEnabled = isShuffleEnabled,
            repeatMode = repeatMode,
            isFavorite = isFavorite,
            accessToken = accessToken,
            isDownloaded = isDownloaded,
            downloadProgress = downloadProgress,
            sleepTimerActive = sleepTimerActive,
            isRadioMode = isRadioMode,
            onSeekTo = onSeekTo,
            onPlayPause = onPlayPauseClick,
            onPrevious = onPreviousClick,
            onNext = onNextClick,
            onShuffleClick = onShuffleClick,
            onRepeatClick = onRepeatClick,
            onToggleFavorite = onToggleFavorite,
            onCollapse = onCollapseClick,
            onDownloadClick = onDownloadClick,
            onAddToPlaylist = onAddToPlaylist,
            onOpenQueue = { showQueue = true },
            onOpenEqualizer = { showEqualizer = true },
            onOpenSleepTimer = { showSleepTimer = true },
            modifier = modifier
        )
    } else {
    Column(
        modifier = modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .windowInsetsPadding(WindowInsets.statusBars)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        // Top bar
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            IconButton(onClick = onCollapseClick) {
                Icon(
                    imageVector = Icons.Default.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.player_content_description_collapse),
                    tint = MaterialTheme.colorScheme.onBackground
                )
            }

            Text(
                text = stringResource(R.string.player_title_now_playing),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onBackground
            )

            Row {
                if (!isRadioMode) {
                // Download button
                IconButton(onClick = { if (!isDownloaded && downloadProgress == null) onDownloadClick() }) {
                    when {
                        downloadProgress != null -> {
                            CircularProgressIndicator(
                                progress = { downloadProgress },
                                modifier = Modifier.size(24.dp),
                                color = MaterialTheme.colorScheme.primary,
                                strokeWidth = 2.dp
                            )
                        }
                        isDownloaded -> {
                            Icon(
                                imageVector = Icons.Default.DownloadDone,
                                contentDescription = stringResource(R.string.player_content_description_downloaded),
                                tint = MaterialTheme.colorScheme.primary
                            )
                        }
                        else -> {
                            Icon(
                                imageVector = Icons.Default.Download,
                                contentDescription = stringResource(R.string.player_content_description_download),
                                tint = MaterialTheme.colorScheme.onBackground
                            )
                        }
                    }
                }

                // Add to playlist button
                IconButton(onClick = onAddToPlaylist) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Filled.PlaylistAdd,
                        contentDescription = stringResource(R.string.player_content_description_add_to_playlist),
                        tint = MaterialTheme.colorScheme.onBackground
                    )
                }

                // Sleep timer button
                IconButton(onClick = { showSleepTimer = true }) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Icon(
                            imageVector = Icons.Default.Bedtime,
                            contentDescription = stringResource(R.string.player_content_description_sleep_timer),
                            tint = if (sleepTimerActive) MaterialTheme.colorScheme.primary
                                   else MaterialTheme.colorScheme.onBackground
                        )
                        if (sleepTimerActive && sleepTimerRemainingMs > 0) {
                            Text(
                                text = formatTimerCompact(sleepTimerRemainingMs),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary
                            )
                        }
                    }
                }
                } // end !isRadioMode

                IconButton(onClick = { showEqualizer = true }) {
                    Icon(
                        imageVector = Icons.Default.Equalizer,
                        contentDescription = stringResource(R.string.player_content_description_equalizer),
                        tint = MaterialTheme.colorScheme.onBackground
                    )
                }
            }
        }

        Spacer(modifier = Modifier.height(if (isLandscape) 12.dp else 32.dp))

        // Album art — smaller in landscape so controls fit on screen
        val artModifier = if (isLandscape) {
            Modifier.size(180.dp)
        } else {
            Modifier
                .fillMaxWidth(0.85f)
                .aspectRatio(1f)
        }
        Box(
            modifier = artModifier
                .gradientBorder(
                    colors = NeonTheme.colors.borderColors,
                    borderWidth = 1.dp,
                    cornerRadius = 16.dp
                )
                .clip(RoundedCornerShape(16.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant)
        ) {
            AsyncImage(
                model = song.coverUrl,
                contentDescription = song.title,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize()
            )
        }

        // Art credit
        if (!song.artCredit.isNullOrBlank()) {
            val artCreditUrl = song.artCreditUrl
            Spacer(modifier = Modifier.height(8.dp))
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(16.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f))
                    .then(
                        if (artCreditUrl != null) {
                            Modifier.clickable {
                                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(artCreditUrl))
                                context.startActivity(intent)
                            }
                        } else {
                            Modifier
                        }
                    )
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Icon(
                    imageVector = Icons.Default.Brush,
                    contentDescription = stringResource(R.string.player_content_description_art_credit),
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(14.dp)
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = song.artCredit,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                    textDecoration = if (artCreditUrl != null) TextDecoration.Underline else null
                )
            }
            Spacer(modifier = Modifier.height(24.dp))
        } else {
            Spacer(modifier = Modifier.height(32.dp))
        }

        // Song title and artist with action icons
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            IconButton(onClick = { showLyrics = true }) {
                Icon(
                    imageVector = Icons.Default.Lyrics,
                    contentDescription = stringResource(R.string.player_content_description_view_lyrics),
                    tint = MaterialTheme.colorScheme.primary
                )
            }

            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f)
            ) {
                Text(
                    text = song.title,
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center
                )
                Text(
                    text = song.artist,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center
                )
                Text(
                    text = song.coverArtist,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center
                )
            }

            IconButton(onClick = onToggleFavorite) {
                Icon(
                    imageVector = if (isFavorite) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                    contentDescription = if (isFavorite) stringResource(R.string.player_content_description_remove_favorite) else stringResource(R.string.player_content_description_add_favorite),
                    tint = if (isFavorite) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }

        Spacer(modifier = Modifier.height(24.dp))

        if (isRadioMode) {
            RadioLiveIndicator(
                isPlaying = isPlaying,
                listenerCount = radioListenerCount
            )

            RadioProgressSection(
                fallbackProgress = progress,
                fallbackPosition = currentPosition,
                fallbackDuration = duration,
                playbackProgressFlow = playbackProgressFlow
            )

            Spacer(modifier = Modifier.height(24.dp))

            // Single play/pause button (acts as Stop/Listen)
            Box(
                modifier = Modifier
                    .size(80.dp)
                    .then(
                        if (isPlaying) Modifier.pulsingGlow(
                            color = NeonTheme.colors.glowColor,
                            baseRadius = 12.dp,
                            cornerRadius = 40.dp
                        ) else Modifier
                    )
                    .clip(CircleShape)
                    .background(
                        if (isPlaying) MaterialTheme.colorScheme.error
                        else MaterialTheme.colorScheme.primary
                    ),
                contentAlignment = Alignment.Center
            ) {
                IconButton(
                    onClick = onPlayPauseClick,
                    modifier = Modifier.fillMaxSize()
                ) {
                    Icon(
                        imageVector = if (isPlaying) Icons.Default.Stop else Icons.Default.PlayArrow,
                        contentDescription = if (isPlaying) stringResource(R.string.player_content_description_stop) else stringResource(R.string.player_content_description_listen),
                        tint = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier.size(44.dp)
                    )
                }
            }

            Spacer(modifier = Modifier.height(8.dp))

            Text(
                text = if (isPlaying) stringResource(R.string.player_label_stop_listening) else stringResource(R.string.player_label_listen_live),
                style = CyberLabelStyle,
                color = if (isPlaying) MaterialTheme.colorScheme.error
                        else MaterialTheme.colorScheme.primary
            )
        } else {

        // Progress bar (isolated so 10Hz progress ticks don't recompose art/controls)
        PlayerProgressSection(
            fallbackProgress = progress,
            fallbackPosition = currentPosition,
            fallbackDuration = duration,
            playbackProgressFlow = playbackProgressFlow,
            onSeekTo = onSeekTo
        )

        Spacer(modifier = Modifier.height(16.dp))

        // Playback controls
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically
        ) {
            IconButton(onClick = onShuffleClick) {
                Icon(
                    imageVector = Icons.Default.Shuffle,
                    contentDescription = stringResource(R.string.player_content_description_shuffle),
                    tint = if (isShuffleEnabled)
                        MaterialTheme.colorScheme.primary
                    else
                        MaterialTheme.colorScheme.onSurfaceVariant
                )
            }

            IconButton(
                onClick = onPreviousClick,
                modifier = Modifier.size(56.dp)
            ) {
                Icon(
                    imageVector = Icons.Default.SkipPrevious,
                    contentDescription = stringResource(R.string.player_content_description_previous),
                    tint = MaterialTheme.colorScheme.onBackground,
                    modifier = Modifier.size(36.dp)
                )
            }

            // Play/Pause button
            Box(
                modifier = Modifier
                    .size(72.dp)
                    .then(
                        if (isPlaying) Modifier.pulsingGlow(
                            color = NeonTheme.colors.glowColor,
                            baseRadius = 10.dp,
                            cornerRadius = 36.dp
                        ) else Modifier
                    )
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.primary),
                contentAlignment = Alignment.Center
            ) {
                IconButton(
                    onClick = onPlayPauseClick,
                    modifier = Modifier.fillMaxSize()
                ) {
                    Icon(
                        imageVector = if (isPlaying) Icons.Default.Pause else Icons.Default.PlayArrow,
                        contentDescription = if (isPlaying) stringResource(R.string.player_content_description_pause) else stringResource(R.string.player_content_description_play),
                        tint = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier.size(40.dp)
                    )
                }
            }

            IconButton(
                onClick = onNextClick,
                modifier = Modifier.size(56.dp)
            ) {
                Icon(
                    imageVector = Icons.Default.SkipNext,
                    contentDescription = stringResource(R.string.player_content_description_next),
                    tint = MaterialTheme.colorScheme.onBackground,
                    modifier = Modifier.size(36.dp)
                )
            }

            IconButton(onClick = onRepeatClick) {
                Icon(
                    imageVector = when (repeatMode) {
                        RepeatMode.ONE -> Icons.Default.RepeatOne
                        else -> Icons.Default.Repeat
                    },
                    contentDescription = stringResource(R.string.player_content_description_repeat),
                    tint = when (repeatMode) {
                        RepeatMode.OFF -> MaterialTheme.colorScheme.onSurfaceVariant
                        else -> MaterialTheme.colorScheme.primary
                    }
                )
            }
        }

        Spacer(modifier = Modifier.height(24.dp))

        // View Queue button
        Button(
            onClick = { showQueue = true },
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.surface.copy(alpha = 0.7f),
                contentColor = MaterialTheme.colorScheme.primary
            ),
            shape = RoundedCornerShape(24.dp),
            modifier = Modifier
                .fillMaxWidth(0.6f)
                .height(48.dp)
        ) {
            Text(
                text = stringResource(R.string.player_button_view_queue),
                style = CyberLabelStyle,
                color = MaterialTheme.colorScheme.primary
            )
        }
        } // end !isRadioMode controls
    }
    } // end else — phone/portrait layout

    // Immersive Apple-style lyrics (hosted in a near-full-height bottom sheet,
    // which handles system-bar insets correctly — a Dialog window clipped the
    // bottom transport row).
    if (showLyrics) {
        ModalBottomSheet(
            onDismissRequest = { showLyrics = false },
            sheetState = lyricsSheetState,
            dragHandle = null,
            containerColor = MaterialTheme.colorScheme.background
        ) {
            PlayerImmersiveLyricsSheet(
                song = song,
                isPlaying = isPlaying,
                fallbackPosition = currentPosition,
                fallbackDuration = duration,
                playbackProgressFlow = playbackProgressFlow,
                onSeekTo = onSeekTo,
                onPlayPause = onPlayPauseClick,
                onPrevious = onPreviousClick,
                onNext = onNextClick,
                accessToken = accessToken,
                onClose = { showLyrics = false }
            )
        }
    }

    // Queue bottom sheet
    if (showQueue) {
        ModalBottomSheet(
            onDismissRequest = { showQueue = false },
            sheetState = queueSheetState,
            containerColor = MaterialTheme.colorScheme.surface,
            tonalElevation = 0.dp
        ) {
            QueueContent(
                currentSong = song,
                upNext = upNext,
                afterQueue = afterQueue,
                onSongClick = { entry, fromAfter ->
                    onQueueSongClick(entry, fromAfter)
                    showQueue = false
                },
                onQueueAction = onQueueAction,
                onQueueMove = onQueueMove,
                onAfterQueueMoveToUpNext = onAfterQueueMoveToUpNext,
                onRerollAfterQueue = onRerollAfterQueue,
                onClose = { showQueue = false }
            )
        }
    }

    // Equalizer bottom sheet
    if (showEqualizer) {
        ModalBottomSheet(
            onDismissRequest = { showEqualizer = false },
            sheetState = equalizerSheetState,
            containerColor = MaterialTheme.colorScheme.surface
        ) {
            EqualizerContent(
                onClose = { showEqualizer = false }
            )
        }
    }

    // Sleep timer bottom sheet
    if (showSleepTimer) {
        ModalBottomSheet(
            onDismissRequest = { showSleepTimer = false },
            sheetState = sleepTimerSheetState,
            containerColor = MaterialTheme.colorScheme.surface
        ) {
            SleepTimerContent(
                sleepTimerActive = sleepTimerActive,
                sleepTimerRemainingMs = sleepTimerRemainingMs,
                onSetTimer = { minutes ->
                    onSetSleepTimer(minutes)
                    showSleepTimer = false
                },
                onSetEndOfSong = {
                    onSetSleepTimerEndOfSong()
                    showSleepTimer = false
                },
                onCancelTimer = {
                    onCancelSleepTimer()
                },
                onClose = { showSleepTimer = false }
            )
        }
    }
}

@Composable
private fun SleepTimerContent(
    sleepTimerActive: Boolean,
    sleepTimerRemainingMs: Long,
    onSetTimer: (Int) -> Unit,
    onSetEndOfSong: () -> Unit,
    onCancelTimer: () -> Unit,
    onClose: () -> Unit
) {
    val presets = listOf(5, 15, 30, 45, 60, 90, 120)

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp)
    ) {
        // Header
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = Icons.Default.Bedtime,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(28.dp)
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.sleep_timer_title),
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface
                )
            }
            IconButton(onClick = onClose) {
                Icon(
                    imageVector = Icons.Default.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.sleep_timer_content_description_close),
                    tint = MaterialTheme.colorScheme.onSurface
                )
            }
        }

        Spacer(modifier = Modifier.height(16.dp))

        if (sleepTimerActive) {
            // Active timer display
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(MaterialTheme.colorScheme.primary.copy(alpha = 0.1f))
                    .padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Text(
                    text = stringResource(R.string.sleep_timer_label_active),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.primary
                )
                Spacer(modifier = Modifier.height(8.dp))
                Text(
                    text = if (sleepTimerRemainingMs > 0) formatTimerDisplay(sleepTimerRemainingMs)
                           else stringResource(R.string.sleep_timer_label_end_of_song),
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.primary
                )
                Spacer(modifier = Modifier.height(16.dp))
                Button(
                    onClick = onCancelTimer,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.error,
                        contentColor = MaterialTheme.colorScheme.onError
                    ),
                    shape = RoundedCornerShape(24.dp)
                ) {
                    Text(stringResource(R.string.sleep_timer_button_cancel))
                }
            }
        } else {
            // Timer presets
            Text(
                text = stringResource(R.string.sleep_timer_label_stop_after),
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface
            )
            Spacer(modifier = Modifier.height(12.dp))

            // Preset chips in a flow layout
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                presets.forEach { minutes ->
                    val label = if (minutes < 60) "${minutes} min"
                                else "${minutes / 60}h${if (minutes % 60 > 0) " ${minutes % 60}m" else ""}"
                    FilterChip(
                        selected = false,
                        onClick = { onSetTimer(minutes) },
                        label = { Text(label) },
                        colors = FilterChipDefaults.filterChipColors(
                            containerColor = MaterialTheme.colorScheme.surfaceVariant,
                            labelColor = MaterialTheme.colorScheme.onSurface
                        )
                    )
                }
            }

            Spacer(modifier = Modifier.height(16.dp))

            // End of song option
            FilterChip(
                selected = false,
                onClick = onSetEndOfSong,
                label = { Text(stringResource(R.string.sleep_timer_chip_end_of_song)) },
                leadingIcon = {
                    Icon(
                        imageVector = Icons.Default.Bedtime,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp)
                    )
                },
                colors = FilterChipDefaults.filterChipColors(
                    containerColor = MaterialTheme.colorScheme.surfaceVariant,
                    labelColor = MaterialTheme.colorScheme.onSurface
                )
            )
        }

        Spacer(modifier = Modifier.height(32.dp))
    }
}

private fun formatTimerDisplay(millis: Long): String {
    if (millis <= 0) return "0:00"
    val totalSeconds = millis / 1000
    val hours = totalSeconds / 3600
    val minutes = (totalSeconds % 3600) / 60
    val seconds = totalSeconds % 60
    return if (hours > 0) {
        "%d:%02d:%02d".format(hours, minutes, seconds)
    } else {
        "%d:%02d".format(minutes, seconds)
    }
}

private fun formatTimerCompact(millis: Long): String {
    if (millis <= 0) return ""
    val totalSeconds = millis / 1000
    val minutes = (totalSeconds + 59) / 60 // Round up
    return if (minutes >= 60) {
        "${minutes / 60}h${if (minutes % 60 > 0) "${minutes % 60}m" else ""}"
    } else {
        "${minutes}m"
    }
}

@Composable
private fun LyricsContent(
    songTitle: String,
    artistName: String,
    songAudioUrl: String,
    currentPosition: Long,
    duration: Long,
    onSeekTo: (Float) -> Unit,
    onClose: () -> Unit
) {
    val context = LocalContext.current
    val lyricsApi = remember { LyricsApi() }
    val neuroApi = remember { NeuroKaraokeApi() }
    val lyricsCache = remember { LyricsCache(context) }
    var lyricLines by remember { mutableStateOf<List<LyricLine>>(emptyList()) }
    var isLoading by remember { mutableStateOf(true) }
    var errorMessage by remember { mutableStateOf<String?>(null) }
    var isSynced by remember { mutableStateOf(false) }
    var lyricsOffset by remember { mutableStateOf(0f) } // Offset in seconds (-10 to +10)
    var lyricsSource by remember { mutableStateOf("lrclib") }

    val listState = rememberLazyListState()

    // Fetch lyrics when song changes (cache → NeuroKaraoke API → LRCLIB fallback)
    LaunchedEffect(songTitle, artistName) {
        isLoading = true
        errorMessage = null
        lyricsSource = "lrclib"

        // Try cache first
        val cached = lyricsCache.getCachedLyrics(songTitle, artistName)
        if (cached != null && (cached.syncedLyrics != null || cached.plainLyrics != null)) {
            lyricsSource = cached.source
            if (!cached.syncedLyrics.isNullOrBlank()) {
                lyricLines = lyricsApi.parseSyncedLyrics(cached.syncedLyrics)
                isSynced = true
            } else if (!cached.plainLyrics.isNullOrBlank()) {
                lyricLines = lyricsApi.parsePlainLyrics(cached.plainLyrics)
                isSynced = false
            }
            isLoading = false
            return@LaunchedEffect
        }

        // Try NeuroKaraoke API first (uses song ID lookup from audio URL)
        var foundLyrics = false
        if (songAudioUrl.isNotBlank()) {
            val songId = neuroApi.findSongIdByAudioUrl(songAudioUrl)
            if (songId != null) {
                neuroApi.fetchSongLyrics(songId).onSuccess { lines ->
                    if (lines.isNotEmpty()) {
                        lyricLines = lines
                        isSynced = true
                        lyricsSource = "neurokaraoke"
                        foundLyrics = true

                        // Convert to LRC format for cache compatibility
                        val lrcContent = lines.joinToString("\n") { line ->
                            val totalSec = line.timestamp / 1000
                            val min = totalSec / 60
                            val sec = totalSec % 60
                            val ms = (line.timestamp % 1000) / 10
                            "[%02d:%02d.%02d]%s".format(min, sec, ms, line.text)
                        }
                        lyricsCache.cacheLyrics(
                            songTitle, artistName, lrcContent, null, "neurokaraoke"
                        )
                    }
                }
            }
        }

        if (foundLyrics) {
            isLoading = false
            return@LaunchedEffect
        }

        // Fallback to LRCLIB
        val result = lyricsApi.searchLyrics(songTitle, artistName)
        result.fold(
            onSuccess = { lyrics ->
                if (lyrics != null) {
                    lyricsCache.cacheLyrics(
                        songTitle = songTitle,
                        artistName = artistName,
                        syncedLyrics = lyrics.syncedLyrics,
                        plainLyrics = lyrics.plainLyrics,
                        source = "lrclib"
                    )

                    if (!lyrics.syncedLyrics.isNullOrBlank()) {
                        lyricLines = lyricsApi.parseSyncedLyrics(lyrics.syncedLyrics)
                        isSynced = true
                    } else if (!lyrics.plainLyrics.isNullOrBlank()) {
                        lyricLines = lyricsApi.parsePlainLyrics(lyrics.plainLyrics)
                        isSynced = false
                    } else {
                        lyricLines = emptyList()
                        lyricsCache.cacheLyrics(songTitle, artistName, null, null)
                    }
                } else {
                    lyricLines = emptyList()
                    lyricsCache.cacheLyrics(songTitle, artistName, null, null)
                }
                isLoading = false
            },
            onFailure = { _ ->
                errorMessage = "Failed to load lyrics"
                isLoading = false
            }
        )
    }

    // Find current line index for synced lyrics (with offset applied)
    val offsetMs = (lyricsOffset * 1000).toLong()
    val adjustedPosition = currentPosition + offsetMs
    // Pre-extract timestamps for O(log n) binary search instead of O(n) linear scan
    val timestamps = remember(lyricLines) { lyricLines.map { it.timestamp } }
    val currentLineIndex = remember(adjustedPosition, timestamps, isSynced) {
        if (!isSynced || timestamps.isEmpty()) -1
        else {
            val insertionPoint = timestamps.binarySearch(adjustedPosition)
            if (insertionPoint >= 0) insertionPoint
            else -(insertionPoint + 1) - 1
        }
    }

    // Auto-scroll to current line
    LaunchedEffect(currentLineIndex) {
        if (currentLineIndex > 0 && isSynced) {
            listState.animateScrollToItem(
                index = maxOf(0, currentLineIndex - 2),
                scrollOffset = 0
            )
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Column {
                Text(
                    text = stringResource(R.string.lyrics_sheet_title),
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface
                )
                if (isSynced && lyricLines.isNotEmpty()) {
                    Text(
                        text = stringResource(R.string.lyrics_subtitle_synced),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.primary.copy(alpha = 0.7f)
                    )
                }
            }
            IconButton(onClick = onClose) {
                Icon(
                    imageVector = Icons.Default.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.common_content_description_close),
                    tint = MaterialTheme.colorScheme.onSurface
                )
            }
        }

        // Offset slider for synced lyrics
        if (isSynced && lyricLines.isNotEmpty()) {
            Spacer(modifier = Modifier.height(8.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    text = stringResource(R.string.lyrics_label_offset),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                Slider(
                    value = lyricsOffset,
                    onValueChange = { lyricsOffset = it },
                    valueRange = -10f..10f,
                    modifier = Modifier
                        .weight(1f)
                        .padding(horizontal = 8.dp)
                )
                Text(
                    text = "${if (lyricsOffset >= 0) "+" else ""}${"%.1f".format(lyricsOffset)}s",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.width(48.dp)
                )
            }
        }

        Spacer(modifier = Modifier.height(16.dp))

        when {
            isLoading -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(300.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        CircularProgressIndicator(
                            color = MaterialTheme.colorScheme.primary
                        )
                        Spacer(modifier = Modifier.height(16.dp))
                        Text(
                            text = stringResource(R.string.lyrics_status_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }
            errorMessage != null -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(200.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = errorMessage.orEmpty(),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.error
                    )
                }
            }
            lyricLines.isEmpty() -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(200.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(
                            text = stringResource(R.string.lyrics_empty_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        Spacer(modifier = Modifier.height(8.dp))
                        Text(
                            text = stringResource(R.string.lyrics_empty_subtitle, songTitle, artistName),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                            textAlign = TextAlign.Center
                        )
                    }
                }
            }
            else -> {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(400.dp)
                ) {
                    itemsIndexed(lyricLines, key = { index, line -> "${index}_${line.timestamp}" }) { index, line ->
                        val isCurrentLine = isSynced && index == currentLineIndex
                        val isPastLine = isSynced && index < currentLineIndex

                        Text(
                            text = line.text.ifBlank { "♪" },
                            style = if (isCurrentLine) {
                                MaterialTheme.typography.titleLarge
                            } else {
                                MaterialTheme.typography.bodyLarge
                            },
                            fontWeight = if (isCurrentLine) FontWeight.Bold else FontWeight.Normal,
                            color = when {
                                isCurrentLine -> MaterialTheme.colorScheme.primary
                                isPastLine -> MaterialTheme.colorScheme.onSurface.copy(alpha = 0.5f)
                                else -> MaterialTheme.colorScheme.onSurface
                            },
                            modifier = Modifier
                                .fillMaxWidth()
                                .then(
                                    if (isSynced && duration > 0) {
                                        Modifier.clickable {
                                            val adjustedTimestamp = line.timestamp - offsetMs
                                            val progress = adjustedTimestamp.toFloat() / duration.toFloat()
                                            onSeekTo(progress.coerceIn(0f, 1f))
                                        }
                                    } else Modifier
                                )
                                .padding(vertical = if (isCurrentLine) 12.dp else 6.dp),
                            textAlign = TextAlign.Center
                        )
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(16.dp))

        // Credit
        Text(
            text = when (lyricsSource) {
                "neurokaraoke" -> stringResource(R.string.lyrics_credit_neurokaraoke)
                else -> stringResource(R.string.lyrics_credit_lrclib)
            },
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
            modifier = Modifier.fillMaxWidth(),
            textAlign = TextAlign.Center
        )

        Spacer(modifier = Modifier.height(16.dp))
    }
}

private const val QUEUE_UP_PREFIX = "up-"
private const val QUEUE_AFTER_PREFIX = "after-"
private const val QUEUE_AFTER_HEADER_KEY = "queue-after-header"
private const val QUEUE_DROP_PLACEHOLDER_KEY = "queue-drop-placeholder"
private val QueueRowHeight = 76.dp

private data class QueueDragState(
    val entryId: String,
    val song: Song,
    val isAfter: Boolean,
    val centerY: Float,
    val heightPx: Float,
    val targetUp: Boolean,
    val targetIndex: Int,
    val accumY: Float = 0f,
    val active: Boolean = true
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QueueContent(
    currentSong: Song,
    upNext: List<QueueEntry>,
    afterQueue: AfterQueueBuffer?,
    onSongClick: (QueueEntry, Boolean) -> Unit,
    onQueueAction: (QueueEntry, QueueAction, Boolean) -> Unit,
    onQueueMove: (String, Int, Boolean) -> Unit,
    onAfterQueueMoveToUpNext: (String, Int) -> Unit,
    onRerollAfterQueue: () -> Unit,
    onClose: () -> Unit
) {
    val afterSongs = afterQueue?.entries.orEmpty().take(AFTER_QUEUE_LIMIT)
    val showAfterQueue = afterSongs.isNotEmpty()
    val afterOnly = upNext.isEmpty() && showAfterQueue
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val fallbackRowHeightPx = with(density) { QueueRowHeight.toPx() }
    val edgeZonePx = with(density) { 56.dp.toPx() }
    val maxScrollStep = with(density) { 14.dp.toPx() }

    var dragState by remember { mutableStateOf<QueueDragState?>(null) }
    var boxCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var afterHeaderHeightPx by remember { mutableStateOf(0) }
    val handleCoords = remember { mutableMapOf<String, LayoutCoordinates>() }
    val latestUpNext = rememberUpdatedState(upNext)
    val latestAfter = rememberUpdatedState(afterSongs)
    val latestOnMove = rememberUpdatedState(onQueueMove)
    val latestOnAfterToUpNext = rememberUpdatedState(onAfterQueueMoveToUpNext)

    val dropPlaceholderIndex = dragState
        ?.takeIf { it.active && it.isAfter && it.targetUp }
        ?.let { it.targetIndex.coerceIn(0, upNext.size) }
    val afterHeaderIndex = upNext.size + if (dropPlaceholderIndex != null) 1 else 0
    val inAfterSection by remember(afterOnly, showAfterQueue, afterHeaderIndex) {
        derivedStateOf {
            if (!showAfterQueue) false
            else if (afterOnly) true
            else {
                val index = listState.firstVisibleItemIndex
                index > afterHeaderIndex ||
                    (index == afterHeaderIndex && afterHeaderHeightPx > 0 &&
                        listState.firstVisibleItemScrollOffset >= afterHeaderHeightPx)
            }
        }
    }

    // After rows dragged above the separator target an Up Next insertion slot;
    // rows in their own section reorder in row-height steps.
    fun processState(state: QueueDragState): QueueDragState {
        if (!state.active) return state
        val layout = listState.layoutInfo
        if (state.isAfter && state.targetUp) {
            val list = latestUpNext.value
            val centerY = state.centerY
            val placeholder = layout.visibleItemsInfo
                .firstOrNull { it.key == QUEUE_DROP_PLACEHOLDER_KEY }
            val overPlaceholder = placeholder != null &&
                centerY >= placeholder.offset.toFloat() &&
                centerY <= (placeholder.offset + placeholder.size).toFloat()
            if (!overPlaceholder) {
                val candidates = layout.visibleItemsInfo.mapNotNull { info ->
                    val key = info.key as? String ?: return@mapNotNull null
                    if (!key.startsWith(QUEUE_UP_PREFIX)) return@mapNotNull null
                    val index = list.indexOfFirst { "$QUEUE_UP_PREFIX${it.instanceId}" == key }
                    if (index < 0) null else index to (info.offset + info.size / 2f)
                }
                val nearest = candidates.minByOrNull { abs(it.second - centerY) }
                val index = when {
                    nearest == null -> if (list.isEmpty()) 0 else list.size
                    centerY < nearest.second -> nearest.first
                    else -> nearest.first + 1
                }
                val target = index.coerceIn(0, list.size)
                if (target != state.targetIndex) return state.copy(targetIndex = target)
            }
            return state
        }
        val sectionIsAfter = state.isAfter && !state.targetUp
        val list = if (sectionIsAfter) latestAfter.value else latestUpNext.value
        if (list.isEmpty()) return state
        val maxIndex = (list.size - 1).coerceAtLeast(0)
        var accum = state.accumY
        var targetIndex = state.targetIndex
        val steps = (accum / state.heightPx).roundToInt()
        if (steps != 0) {
            val newTarget = (targetIndex + steps).coerceIn(0, maxIndex)
            if (newTarget != targetIndex) {
                targetIndex = newTarget
                accum -= steps * state.heightPx
                latestOnMove.value(state.entryId, newTarget, sectionIsAfter)
            } else {
                accum = accum.coerceIn(-state.heightPx / 2f, state.heightPx / 2f)
            }
        }
        return state.copy(targetIndex = targetIndex, accumY = accum)
    }

    fun processDrag(state: QueueDragState, deltaY: Float): QueueDragState {
        if (!state.active) return state
        val layout = listState.layoutInfo
        val viewportStart = layout.viewportStartOffset.toFloat()
        val viewportEnd = layout.viewportEndOffset.toFloat()
        if (viewportEnd <= viewportStart) return state
        val margin = state.heightPx * 0.25f
        val centerY = (state.centerY + deltaY).coerceIn(viewportStart + margin, viewportEnd - margin)
        var next = state.copy(centerY = centerY, accumY = state.accumY + deltaY)
        if (state.isAfter) {
            val afterHeader = layout.visibleItemsInfo
                .firstOrNull { it.key == QUEUE_AFTER_HEADER_KEY }
            val boundary = afterHeader?.let { (it.offset + it.size).toFloat() }
                ?: (layout.viewportStartOffset + edgeZonePx * 0.5f)
            val targetUp = centerY < boundary
            if (targetUp != state.targetUp) {
                if (targetUp) {
                    val list = latestUpNext.value
                    next = next.copy(
                        targetUp = true,
                        targetIndex = if (list.isEmpty()) 0 else list.size,
                        accumY = 0f
                    )
                } else {
                    val list = latestAfter.value
                    val index = list.indexOfFirst { it.instanceId == state.entryId }
                    next = next.copy(
                        targetUp = false,
                        targetIndex = index.coerceAtLeast(0).coerceIn(0, (list.size - 1).coerceAtLeast(0)),
                        accumY = 0f
                    )
                }
            }
        } else if (!state.targetUp) {
            next = next.copy(targetUp = true)
        }
        return processState(next)
    }

    fun finishDrag() {
        val current = dragState ?: return
        if (!current.active) return
        if (current.isAfter && current.targetUp) {
            dragState = null
            latestOnAfterToUpNext.value(current.entryId, current.targetIndex)
            return
        }
        val key = "${if (current.isAfter) QUEUE_AFTER_PREFIX else QUEUE_UP_PREFIX}${current.entryId}"
        val slotCenter = listState.layoutInfo.visibleItemsInfo
            .firstOrNull { it.key == key }
            ?.let { it.offset + it.size / 2f }
        dragState = current.copy(active = false)
        scope.launch {
            if (slotCenter != null) {
                val anim = Animatable(current.centerY)
                anim.animateTo(
                    targetValue = slotCenter,
                    animationSpec = spring(
                        dampingRatio = 0.72f,
                        stiffness = Spring.StiffnessMediumLow
                    )
                ) {
                    val settled = dragState
                    if (settled?.entryId == current.entryId && !settled.active) {
                        dragState = settled.copy(centerY = value)
                    }
                }
            } else {
                delay(140L)
            }
            val settled = dragState
            if (settled?.entryId == current.entryId && !settled.active) {
                dragState = null
            }
        }
    }

    LaunchedEffect(dragState?.entryId, dragState?.isAfter, dragState?.active) {
        while (isActive) {
            val current = dragState
            if (current == null || !current.active) break
            val layout = listState.layoutInfo
            val topEdge = layout.viewportStartOffset + edgeZonePx
            val bottomEdge = layout.viewportEndOffset - edgeZonePx
            val delta = when {
                current.centerY < topEdge ->
                    -maxScrollStep * ((topEdge - current.centerY) / edgeZonePx).coerceIn(0f, 1f)
                current.centerY > bottomEdge ->
                    maxScrollStep * ((current.centerY - bottomEdge) / edgeZonePx).coerceIn(0f, 1f)
                else -> 0f
            }
            if (delta != 0f) {
                val consumed = listState.scrollBy(delta)
                if (consumed != 0f) {
                    val latest = dragState
                    if (latest != null && latest.active && latest.entryId == current.entryId) {
                        dragState = if (latest.isAfter && latest.targetUp) {
                            processState(latest)
                        } else {
                            processState(latest.copy(accumY = latest.accumY + consumed))
                        }
                    }
                }
            }
            delay(16L)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(
                text = stringResource(R.string.queue_sheet_title),
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurface
            )
            IconButton(onClick = onClose) {
                Icon(
                    imageVector = Icons.Default.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.common_content_description_close),
                    tint = MaterialTheme.colorScheme.onSurface
                )
            }
        }

        Spacer(modifier = Modifier.height(12.dp))

        // Now Playing
        Text(
            text = stringResource(R.string.queue_label_now_playing),
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.primary
        )

        Spacer(modifier = Modifier.height(8.dp))

        QueueItem(
            song = currentSong,
            isPlaying = true,
            onClick = null
        )

        Spacer(modifier = Modifier.height(8.dp))

        QueueSectionHeader(
            title = if (inAfterSection) stringResource(R.string.queue_label_after_queue)
                else stringResource(R.string.queue_label_up_next, upNext.size),
            afterQueue = inAfterSection,
            onReroll = if (inAfterSection) onRerollAfterQueue else null,
            showDivider = false,
            modifier = Modifier.heightIn(min = 44.dp)
        )

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(300.dp)
                .onGloballyPositioned { boxCoords = it }
                .pointerInput(Unit) {
                    val touchSlop = viewConfiguration.touchSlop
                    awaitPointerEventScope {
                        while (true) {
                            val down = awaitFirstDown(
                                requireUnconsumed = false,
                                pass = PointerEventPass.Initial
                            )
                            val coords = boxCoords ?: continue
                            val hitKey = handleCoords.entries.firstOrNull { (_, handle) ->
                                handle.isAttached &&
                                    coords.localBoundingBoxOf(handle).contains(down.position)
                            }?.key ?: continue
                            val isAfter = hitKey.startsWith(QUEUE_AFTER_PREFIX)
                            val prefix = if (isAfter) QUEUE_AFTER_PREFIX else QUEUE_UP_PREFIX
                            val entryId = hitKey.removePrefix(prefix)
                            val source = if (isAfter) latestAfter.value else latestUpNext.value
                            val entryIndex = source.indexOfFirst { it.instanceId == entryId }
                            val entry = source.getOrNull(entryIndex) ?: continue
                            val itemInfo = listState.layoutInfo.visibleItemsInfo
                                .firstOrNull { it.key == hitKey }
                            val startCenter = itemInfo?.let { it.offset + it.size / 2f } ?: down.position.y
                            val rowHeight = itemInfo?.size?.toFloat() ?: fallbackRowHeightPx
                            val startY = down.position.y
                            val startX = down.position.x
                            down.consume()
                            var dragging = false
                            try {
                                while (true) {
                                    val event = awaitPointerEvent(PointerEventPass.Initial)
                                    val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                    val delta = change.positionChange()
                                    val pressed = change.pressed
                                    change.consume()
                                    if (!pressed) break
                                    if (!dragging) {
                                        if (abs(change.position.x - startX) > touchSlop ||
                                            abs(change.position.y - startY) > touchSlop
                                        ) {
                                            dragging = true
                                            dragState = processDrag(
                                                QueueDragState(
                                                    entryId = entryId,
                                                    song = entry.song,
                                                    isAfter = isAfter,
                                                    centerY = startCenter,
                                                    heightPx = rowHeight,
                                                    targetUp = !isAfter,
                                                    targetIndex = entryIndex
                                                ),
                                                change.position.y - startY
                                            )
                                        }
                                    } else {
                                        val current = dragState
                                            ?.takeIf { it.active && it.entryId == entryId }
                                            ?: break
                                        dragState = processDrag(current, delta.y)
                                    }
                                }
                            } finally {
                                if (dragging) finishDrag()
                            }
                        }
                    }
                }
        ) {
            LazyColumn(
                state = listState,
                modifier = Modifier.fillMaxSize()
            ) {
                val placeholderIndex = dropPlaceholderIndex
                val upDisplayCount = upNext.size + if (placeholderIndex != null) 1 else 0
                items(
                    count = upDisplayCount,
                    key = { displayIndex ->
                        when {
                            placeholderIndex == null -> "$QUEUE_UP_PREFIX${upNext[displayIndex].instanceId}"
                            displayIndex == placeholderIndex -> QUEUE_DROP_PLACEHOLDER_KEY
                            displayIndex > placeholderIndex ->
                                "$QUEUE_UP_PREFIX${upNext[displayIndex - 1].instanceId}"
                            else -> "$QUEUE_UP_PREFIX${upNext[displayIndex].instanceId}"
                        }
                    }
                ) { displayIndex ->
                    if (placeholderIndex != null && displayIndex == placeholderIndex) {
                        QueueDropPlaceholder()
                        return@items
                    }
                    val entry = if (placeholderIndex != null && displayIndex > placeholderIndex) {
                        upNext[displayIndex - 1]
                    } else {
                        upNext[displayIndex]
                    }
                    val dragKey = "$QUEUE_UP_PREFIX${entry.instanceId}"
                    val isDragging = dragState?.entryId == entry.instanceId && dragState?.isAfter == false
                    DisposableEffect(dragKey) {
                        onDispose { handleCoords.remove(dragKey) }
                    }
                    QueueListRow(
                        entry = entry,
                        fromAfterQueue = false,
                        isDragging = isDragging,
                        onSongClick = onSongClick,
                        onQueueAction = onQueueAction,
                        onDragHandlePositioned = { handleCoords[dragKey] = it }
                    )
                }
                if (upNext.isEmpty() && !showAfterQueue) {
                    item(key = "queue-empty") {
                        Text(
                            text = stringResource(R.string.queue_label_empty),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(vertical = 8.dp)
                        )
                    }
                }
                if (showAfterQueue) {
                    if (!afterOnly) {
                        item(key = QUEUE_AFTER_HEADER_KEY) {
                            QueueSectionHeader(
                                title = stringResource(R.string.queue_label_after_queue),
                                afterQueue = true,
                                onReroll = onRerollAfterQueue,
                                modifier = Modifier.onSizeChanged { afterHeaderHeightPx = it.height }
                            )
                        }
                    }
                    itemsIndexed(
                        afterSongs,
                        key = { _, entry -> "$QUEUE_AFTER_PREFIX${entry.instanceId}" }
                    ) { _, entry ->
                        val dragKey = "$QUEUE_AFTER_PREFIX${entry.instanceId}"
                        val isDragging = dragState?.entryId == entry.instanceId && dragState?.isAfter == true
                        DisposableEffect(dragKey) {
                            onDispose { handleCoords.remove(dragKey) }
                        }
                        QueueListRow(
                            entry = entry,
                            fromAfterQueue = true,
                            isDragging = isDragging,
                            onSongClick = onSongClick,
                            onQueueAction = onQueueAction,
                            onDragHandlePositioned = { handleCoords[dragKey] = it }
                        )
                    }
                }
            }

            dragState?.let { ds ->
                val lift by animateFloatAsState(
                    targetValue = if (ds.active) 1f else 0f,
                    animationSpec = spring(
                        dampingRatio = Spring.DampingRatioNoBouncy,
                        stiffness = Spring.StiffnessMediumLow
                    ),
                    label = "queueDragLift"
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .zIndex(10f)
                        .offset { IntOffset(0, (ds.centerY - ds.heightPx / 2f).roundToInt()) }
                        .graphicsLayer {
                            val scale = 1f + 0.03f * lift
                            scaleX = scale
                            scaleY = scale
                            shadowElevation = 14.dp.toPx() * lift
                            shape = RoundedCornerShape(12.dp)
                            alpha = 0.25f + 0.75f * lift
                        }
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        QueueItem(
                            song = ds.song,
                            isPlaying = false,
                            isAfterQueue = ds.isAfter && !ds.targetUp,
                            showDragHandle = true
                        )
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(32.dp))
    }
}

@Composable
private fun PlayerProgressSection(
    fallbackProgress: Float,
    fallbackPosition: Long,
    fallbackDuration: Long,
    playbackProgressFlow: StateFlow<PlaybackProgress>?,
    onSeekTo: (Float) -> Unit
) {
    val progressState = playbackProgressFlow?.collectAsStateWithLifecycle()?.value
    val progress = progressState?.progress ?: fallbackProgress
    val currentPosition = progressState?.currentPosition ?: fallbackPosition
    val duration = progressState?.duration?.takeIf { it > 0 } ?: fallbackDuration

    var isSeeking by remember { mutableStateOf(false) }
    var seekProgress by remember { mutableStateOf(0f) }
    val displayProgress = if (isSeeking) seekProgress else progress

    Column(
        modifier = Modifier.fillMaxWidth()
    ) {
        Slider(
            value = displayProgress,
            onValueChange = { newProgress ->
                isSeeking = true
                seekProgress = newProgress
            },
            onValueChangeFinished = {
                onSeekTo(seekProgress)
                isSeeking = false
            },
            colors = SliderDefaults.colors(
                thumbColor = MaterialTheme.colorScheme.primary,
                activeTrackColor = MaterialTheme.colorScheme.primary,
                inactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant
            )
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Text(
                text = formatTime(if (isSeeking) (seekProgress * duration).toLong() else currentPosition),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            Text(
                text = formatTime(duration),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

@Composable
private fun RadioProgressSection(
    fallbackProgress: Float,
    fallbackPosition: Long,
    fallbackDuration: Long,
    playbackProgressFlow: StateFlow<PlaybackProgress>?
) {
    val progressState = playbackProgressFlow?.collectAsStateWithLifecycle()?.value
    val progress = progressState?.progress ?: fallbackProgress
    val currentPosition = progressState?.currentPosition ?: fallbackPosition
    val duration = progressState?.duration?.takeIf { it > 0 } ?: fallbackDuration

    if (duration > 0) {
        Spacer(modifier = Modifier.height(24.dp))
        Column(modifier = Modifier.fillMaxWidth()) {
            Slider(
                value = progress.coerceIn(0f, 1f),
                onValueChange = {},
                enabled = false,
                colors = SliderDefaults.colors(
                    disabledThumbColor = Color.Transparent,
                    disabledActiveTrackColor = MaterialTheme.colorScheme.primary,
                    disabledInactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant
                )
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Text(
                    text = formatTime(currentPosition),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                Text(
                    text = formatTime(duration),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
    }
}

@Composable
private fun PlayerImmersiveLyricsSheet(
    song: Song,
    isPlaying: Boolean,
    fallbackPosition: Long,
    fallbackDuration: Long,
    playbackProgressFlow: StateFlow<PlaybackProgress>?,
    onSeekTo: (Float) -> Unit,
    onPlayPause: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    accessToken: String?,
    onClose: () -> Unit
) {
    val progressState = playbackProgressFlow?.collectAsStateWithLifecycle()?.value
    val currentPosition = progressState?.currentPosition ?: fallbackPosition
    val duration = progressState?.duration?.takeIf { it > 0 } ?: fallbackDuration

    ImmersiveLyricsView(
        song = song,
        isPlaying = isPlaying,
        currentPosition = currentPosition,
        duration = duration,
        onSeekTo = onSeekTo,
        onPlayPause = onPlayPause,
        onPrevious = onPrevious,
        onNext = onNext,
        accessToken = accessToken,
        onClose = onClose
    )
}


@Composable
private fun QueueRerollButton(onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier.size(32.dp)
    ) {
        Icon(
            imageVector = Icons.Default.Refresh,
            contentDescription = stringResource(R.string.queue_action_reroll),
            tint = MaterialTheme.colorScheme.primary,
            modifier = Modifier.size(18.dp)
        )
    }
}

@Composable
private fun QueueSectionHeader(
    title: String,
    afterQueue: Boolean,
    onReroll: (() -> Unit)? = null,
    showDivider: Boolean = true,
    modifier: Modifier = Modifier
) {
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = 6.dp, bottom = 6.dp),
        verticalArrangement = Arrangement.Center
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box(
                modifier = Modifier
                    .width(3.dp)
                    .height(16.dp)
                    .clip(RoundedCornerShape(2.dp))
                    .background(
                        if (afterQueue) MaterialTheme.colorScheme.primary
                        else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f)
                    )
            )
            Spacer(modifier = Modifier.width(8.dp))
            if (afterQueue) {
                GradientText(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(1f)
                )
            } else {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f)
                )
            }
            if (afterQueue && onReroll != null) {
                QueueRerollButton(onClick = onReroll)
            }
        }
        if (afterQueue && showDivider) {
            Spacer(modifier = Modifier.height(4.dp))
            AccentDivider()
        }
    }
}

@Composable
private fun QueueDropPlaceholder() {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(QueueRowHeight)
            .padding(bottom = 4.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.primary.copy(alpha = 0.08f))
            .subtleBorder(
                color = MaterialTheme.colorScheme.primary,
                alpha = 0.28f,
                cornerRadius = 12.dp
            )
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun LazyItemScope.QueueListRow(
    entry: QueueEntry,
    fromAfterQueue: Boolean,
    isDragging: Boolean,
    onSongClick: (QueueEntry, Boolean) -> Unit,
    onQueueAction: (QueueEntry, QueueAction, Boolean) -> Unit,
    onDragHandlePositioned: (LayoutCoordinates) -> Unit
) {
    QueueItem(
        song = entry.song,
        isPlaying = false,
        onClick = { onSongClick(entry, fromAfterQueue) },
        showMenu = true,
        onAction = { action -> onQueueAction(entry, action, fromAfterQueue) },
        isAfterQueue = fromAfterQueue,
        showDragHandle = true,
        dragModifier = Modifier.onGloballyPositioned(onDragHandlePositioned),
        modifier = Modifier
            .zIndex(if (isDragging) 10f else 0f)
            .then(
                if (!isDragging) Modifier.animateItemPlacement(
                    animationSpec = spring(
                        dampingRatio = 0.75f,
                        stiffness = Spring.StiffnessMediumLow
                    )
                ) else Modifier
            )
            .graphicsLayer { alpha = if (isDragging) 0f else 1f }
    )
}

@Composable
private fun QueueItem(
    song: Song,
    isPlaying: Boolean,
    onClick: (() -> Unit)? = null,
    showMenu: Boolean = false,
    onAction: ((QueueAction) -> Unit)? = null,
    isAfterQueue: Boolean = false,
    showDragHandle: Boolean = false,
    dragModifier: Modifier = Modifier,
    modifier: Modifier = Modifier
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .background(
                when {
                    isPlaying -> MaterialTheme.colorScheme.primary.copy(alpha = 0.14f)
                    isAfterQueue -> MaterialTheme.colorScheme.primary.copy(alpha = 0.05f)
                    else -> MaterialTheme.colorScheme.surface.copy(alpha = 0.55f)
                }
            )
            .then(
                if (isPlaying) {
                    Modifier.gradientBorder(
                        colors = NeonTheme.colors.borderColors,
                        borderWidth = 1.dp,
                        cornerRadius = 12.dp
                    )
                } else {
                    Modifier.subtleBorder(
                        color = if (isAfterQueue) MaterialTheme.colorScheme.primary else Color.White,
                        alpha = if (isAfterQueue) 0.18f else 0.06f,
                        cornerRadius = 12.dp
                    )
                }
            )
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        // Cover art
        AsyncImage(
            model = song.coverUrl,
            contentDescription = song.title,
            contentScale = ContentScale.Crop,
            modifier = Modifier
                .size(48.dp)
                .clip(RoundedCornerShape(8.dp))
        )

        Spacer(modifier = Modifier.size(12.dp))

        // Song info
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = song.title,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = if (isPlaying) FontWeight.Bold else FontWeight.Normal,
                color = if (isPlaying) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
            Text(
                text = "${song.artist} • ${song.coverArtist}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }

        if (isPlaying) {
            Icon(
                imageVector = Icons.Default.PlayArrow,
                contentDescription = stringResource(R.string.queue_content_description_playing),
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(24.dp)
            )
        }

        if (showDragHandle) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.55f))
                    .then(dragModifier),
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = Icons.Default.DragHandle,
                    contentDescription = stringResource(R.string.queue_action_reorder),
                    tint = MaterialTheme.colorScheme.primary.copy(alpha = 0.85f),
                    modifier = Modifier.size(20.dp)
                )
            }
        }

        if (showMenu && onAction != null) {
            var menuExpanded by remember { mutableStateOf(false) }
            Box {
                IconButton(
                    onClick = { menuExpanded = true },
                    modifier = Modifier.size(36.dp)
                ) {
                    Icon(
                        imageVector = Icons.Default.MoreVert,
                        contentDescription = stringResource(R.string.queue_action_menu),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                AppDropdownMenu(
                    expanded = menuExpanded,
                    onDismissRequest = { menuExpanded = false },
                    width = 196.dp
                ) {
                    listOf(
                        Triple(QueueAction.PLAY_NOW, R.string.queue_action_play_now, Icons.Default.PlayArrow),
                        Triple(QueueAction.PLAY_NEXT, R.string.queue_action_play_next, Icons.Default.SkipNext),
                        Triple(QueueAction.ADD_TO_QUEUE, R.string.queue_action_add_to_queue, Icons.Default.Add),
                        Triple(QueueAction.REMOVE, R.string.queue_action_remove, Icons.Default.Delete)
                    ).forEach { (action, label, icon) ->
                        val isRemove = action == QueueAction.REMOVE
                        AppDropdownMenuItem(
                            text = stringResource(label),
                            onClick = {
                                menuExpanded = false
                                onAction(action)
                            },
                            icon = icon,
                            iconTint = if (isRemove) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                            textColor = if (isRemove) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface
                        )
                    }
                }
            }
        }
    }

    Spacer(modifier = Modifier.height(4.dp))
}

@Composable
private fun RadioLiveIndicator(isPlaying: Boolean, listenerCount: Int) {
    val transition = rememberInfiniteTransition(label = "live")
    val pulse by transition.animateFloat(
        initialValue = 0.4f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(1000, easing = LinearEasing),
            repeatMode = androidx.compose.animation.core.RepeatMode.Reverse
        ),
        label = "pulse"
    )
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(
            modifier = Modifier
                .size(10.dp)
                .clip(CircleShape)
                .background(
                    if (isPlaying) MaterialTheme.colorScheme.error.copy(alpha = pulse)
                    else MaterialTheme.colorScheme.error.copy(alpha = 0.5f)
                )
        )
        Spacer(modifier = Modifier.width(8.dp))
        Text(
            text = stringResource(R.string.player_label_live),
            style = CyberLabelStyle,
            color = MaterialTheme.colorScheme.error,
            fontWeight = FontWeight.Bold
        )
        if (listenerCount > 0) {
            Spacer(modifier = Modifier.width(12.dp))
            Icon(
                imageVector = Icons.Default.Headphones,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(14.dp)
            )
            Spacer(modifier = Modifier.width(4.dp))
            Text(
                text = stringResource(R.string.player_label_listening_count, listenerCount),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

private fun formatTime(millis: Long): String {
    if (millis <= 0) return "0:00"
    val totalSeconds = millis / 1000
    val minutes = totalSeconds / 60
    val seconds = totalSeconds % 60
    return "%d:%02d".format(minutes, seconds)
}

@Composable
private fun EqualizerContent(
    onClose: () -> Unit
) {
    val eqState by EqualizerManager.state.collectAsState()
    var selectedTab by remember { mutableStateOf(0) }
    val tabs = listOf(stringResource(R.string.equalizer_tab_equalizer), stringResource(R.string.equalizer_tab_bass_boost))

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(16.dp)
    ) {
        // Header
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = Icons.Default.Equalizer,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(28.dp)
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.equalizer_sheet_title),
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface
                )
            }
            IconButton(onClick = onClose) {
                Icon(
                    imageVector = Icons.Default.KeyboardArrowDown,
                    contentDescription = stringResource(R.string.common_content_description_close),
                    tint = MaterialTheme.colorScheme.onSurface
                )
            }
        }

        Spacer(modifier = Modifier.height(12.dp))

        // Tab selector
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            tabs.forEachIndexed { index, title ->
                FilterChip(
                    selected = selectedTab == index,
                    onClick = { selectedTab = index },
                    label = { Text(title) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = MaterialTheme.colorScheme.primary,
                        selectedLabelColor = MaterialTheme.colorScheme.onPrimary
                    )
                )
            }
        }

        Spacer(modifier = Modifier.height(16.dp))

        if (!eqState.isAvailable && !eqState.bassBoostAvailable) {
            // Effects not available
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(200.dp),
                contentAlignment = Alignment.Center
            ) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        text = stringResource(R.string.equalizer_unavailable_title),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = stringResource(R.string.equalizer_unavailable_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }
        } else {
            when (selectedTab) {
                0 -> EqualizerTab(eqState)
                1 -> BassBoostTab(eqState)
            }
        }

        Spacer(modifier = Modifier.height(32.dp))
    }
}

@Composable
private fun EqualizerTab(eqState: com.soul.neurokaraoke.audio.AudioEffectsState) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .height(400.dp)
            .verticalScroll(rememberScrollState())
    ) {
        if (!eqState.isAvailable) {
            Text(
                text = stringResource(R.string.equalizer_not_available_device),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            return@Column
        }

        // Enable/Disable toggle
        EffectToggleRow(
            title = stringResource(R.string.equalizer_toggle_enable),
            checked = eqState.isEnabled,
            onCheckedChange = { EqualizerManager.setEnabled(it) }
        )

        Spacer(modifier = Modifier.height(16.dp))

        // Presets
        if (eqState.presets.isNotEmpty()) {
            Text(
                text = stringResource(R.string.equalizer_label_presets),
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface
            )
            Spacer(modifier = Modifier.height(8.dp))

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                FilterChip(
                    selected = eqState.currentPresetIndex == -1,
                    onClick = { EqualizerManager.resetToFlat() },
                    label = { Text(stringResource(R.string.equalizer_preset_flat)) },
                    colors = FilterChipDefaults.filterChipColors(
                        selectedContainerColor = MaterialTheme.colorScheme.primary,
                        selectedLabelColor = MaterialTheme.colorScheme.onPrimary
                    )
                )

                eqState.presets.forEach { preset ->
                    FilterChip(
                        selected = eqState.currentPresetIndex == preset.index,
                        onClick = { EqualizerManager.usePreset(preset.index) },
                        label = { Text(preset.name) },
                        colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = MaterialTheme.colorScheme.primary,
                            selectedLabelColor = MaterialTheme.colorScheme.onPrimary
                        )
                    )
                }
            }

            Spacer(modifier = Modifier.height(16.dp))
        }

        // Band sliders
        Text(
            text = stringResource(R.string.equalizer_label_frequency_bands),
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurface
        )
        Spacer(modifier = Modifier.height(8.dp))

        eqState.bands.forEach { band ->
            EqualizerBandSlider(
                band = band,
                enabled = eqState.isEnabled,
                onLevelChange = { level ->
                    EqualizerManager.setBandLevel(band.index, level)
                }
            )
            Spacer(modifier = Modifier.height(8.dp))
        }

        Spacer(modifier = Modifier.height(8.dp))

        // Reset button
        Button(
            onClick = { EqualizerManager.resetToFlat() },
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.surfaceVariant,
                contentColor = MaterialTheme.colorScheme.onSurface
            ),
            shape = RoundedCornerShape(8.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            Icon(
                imageVector = Icons.Default.Refresh,
                contentDescription = null,
                modifier = Modifier.size(18.dp)
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text("Reset to Flat")
        }
    }
}

@Composable
private fun BassBoostTab(eqState: com.soul.neurokaraoke.audio.AudioEffectsState) {
    Column(modifier = Modifier.fillMaxWidth()) {
        if (!eqState.bassBoostAvailable) {
            Text(
                text = "Bass Boost not available on this device",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            return@Column
        }

        var bassStrength by remember { mutableStateOf(eqState.bassBoostStrength.toFloat()) }

        // Update local state when external state changes
        LaunchedEffect(eqState.bassBoostStrength) {
            bassStrength = eqState.bassBoostStrength.toFloat()
        }

        // Enable/Disable toggle
        EffectToggleRow(
            title = "Enable Bass Boost",
            checked = eqState.bassBoostEnabled,
            onCheckedChange = { EqualizerManager.setBassBoostEnabled(it) }
        )

        Spacer(modifier = Modifier.height(24.dp))

        // Bass strength slider
        Text(
            text = "Strength",
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurface
        )
        Spacer(modifier = Modifier.height(8.dp))

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f))
                .padding(16.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Text(
                    text = "Bass Level",
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (eqState.bassBoostEnabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
                )
                Text(
                    text = "${(bassStrength / 10).toInt()}%",
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Bold,
                    color = if (eqState.bassBoostEnabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
                )
            }

            Spacer(modifier = Modifier.height(8.dp))

            Slider(
                value = bassStrength,
                onValueChange = { bassStrength = it },
                onValueChangeFinished = { EqualizerManager.setBassBoostStrength(bassStrength.toInt()) },
                valueRange = 0f..1000f,
                enabled = eqState.bassBoostEnabled,
                colors = SliderDefaults.colors(
                    thumbColor = MaterialTheme.colorScheme.primary,
                    activeTrackColor = MaterialTheme.colorScheme.primary,
                    inactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant
                )
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Text("Light", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("Heavy", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun EffectToggleRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            text = title,
            style = MaterialTheme.typography.bodyLarge,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurface
        )
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = MaterialTheme.colorScheme.primary,
                checkedTrackColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.5f)
            )
        )
    }
}

@Composable
private fun EqualizerBandSlider(
    band: com.soul.neurokaraoke.audio.EqualizerBand,
    enabled: Boolean,
    onLevelChange: (Int) -> Unit
) {
    var sliderValue by remember { mutableStateOf(band.currentLevel.toFloat()) }

    // Update local state when external state changes
    LaunchedEffect(band.currentLevel) {
        sliderValue = band.currentLevel.toFloat()
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f))
            .padding(horizontal = 12.dp, vertical = 8.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Text(
                text = EqualizerManager.formatFrequency(band.centerFrequency),
                style = MaterialTheme.typography.bodySmall,
                fontWeight = FontWeight.Medium,
                color = if (enabled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
            )
            Text(
                text = EqualizerManager.formatLevel(sliderValue.toInt()),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }

        Slider(
            value = sliderValue,
            onValueChange = { sliderValue = it },
            onValueChangeFinished = { onLevelChange(sliderValue.toInt()) },
            valueRange = band.minLevel.toFloat()..band.maxLevel.toFloat(),
            enabled = enabled,
            colors = SliderDefaults.colors(
                thumbColor = MaterialTheme.colorScheme.primary,
                activeTrackColor = MaterialTheme.colorScheme.primary,
                inactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant,
                disabledThumbColor = MaterialTheme.colorScheme.onSurfaceVariant,
                disabledActiveTrackColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f)
            )
        )
    }
}
