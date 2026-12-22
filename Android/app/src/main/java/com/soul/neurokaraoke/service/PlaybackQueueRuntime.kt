package com.soul.neurokaraoke.service

import android.os.Handler
import android.os.Looper

/**
 * Bridges media-session "next" requests at the queue end into the ViewModel's queue logic.
 * The service and ViewModel share the same process.
 */
object PlaybackQueueRuntime {
    private val mainHandler = Handler(Looper.getMainLooper())

    @Volatile
    var onQueueEnded: (() -> Unit)? = null

    fun requestQueueEnded() {
        if (onQueueEnded == null) return
        mainHandler.post { onQueueEnded?.invoke() }
    }
}
