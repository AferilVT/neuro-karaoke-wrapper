package com.soul.neurokaraoke.ui.components

import androidx.compose.runtime.staticCompositionLocalOf
import com.soul.neurokaraoke.data.model.Song

/** Queue actions exposed to shared song list menus. */
data class QueueActions(
    val playNow: (Song) -> Unit,
    val playNext: (Song) -> Unit,
    val addToQueue: (Song) -> Unit
)

val LocalQueueActions = staticCompositionLocalOf<QueueActions?> { null }
