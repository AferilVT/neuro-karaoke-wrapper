package com.soul.neurokaraoke.data.util

import com.soul.neurokaraoke.data.model.Song
import java.util.UUID
import kotlin.random.Random

/** One occurrence in the playback queue. Duplicate songs get distinct instance IDs. */
data class QueueEntry(
    val instanceId: String,
    val song: Song
)

enum class AfterQueueMode {
    REPEAT_CYCLE,
    REPEAT_CYCLE_SHUFFLED,
    AUTOPLAY
}

data class AfterQueueBuffer(
    val mode: AfterQueueMode,
    val entries: List<QueueEntry>,
    val shuffleOrder: List<Int>? = null,
    val seedSongId: String? = null
)

enum class QueueEndAction {
    REPEAT_CURRENT,
    WRAP_CYCLE,
    ACTIVATE_AUTOPLAY,
    STOP
}

/** Pure queue rules shared by the ViewModel, service and JVM tests. */
object PlaybackQueuePlanner {

    const val AFTER_QUEUE_LIMIT = 10

    fun newEntry(
        song: Song,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): QueueEntry = QueueEntry(idProvider(), song)

    fun entriesFor(
        songs: List<Song>,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): List<QueueEntry> = songs.map { QueueEntry(idProvider(), it) }

    fun repeatCycleBuffer(
        queue: List<QueueEntry>,
        shuffleOrder: List<Int>? = null
    ): AfterQueueBuffer {
        val validOrder = shuffleOrder?.takeIf { order ->
            order.size == queue.size &&
                order.all { it in queue.indices } &&
                order.toSet().size == queue.size
        }
        return if (validOrder != null) {
            AfterQueueBuffer(
                mode = AfterQueueMode.REPEAT_CYCLE_SHUFFLED,
                entries = validOrder.map { queue[it] },
                shuffleOrder = validOrder
            )
        } else {
            AfterQueueBuffer(AfterQueueMode.REPEAT_CYCLE, queue)
        }
    }

    /**
     * Appends picks while `upNextCount + buffer.size < maxTotal`.
     * [candidates] are preferred (e.g. similar songs), then [fallbackCandidates].
     * Existing picks are kept; explicit queue picks are not re-added.
     */
    fun fillAutoplayBuffer(
        existing: AfterQueueBuffer?,
        upNextCount: Int,
        candidates: List<Song>,
        queuedSongIds: Set<String> = emptySet(),
        fallbackCandidates: List<Song> = emptyList(),
        seedSongId: String? = null,
        maxTotal: Int = AFTER_QUEUE_LIMIT,
        random: Random = Random.Default,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): AfterQueueBuffer {
        val buffer = existing?.takeIf { it.mode == AfterQueueMode.AUTOPLAY }
            ?: AfterQueueBuffer(AfterQueueMode.AUTOPLAY, emptyList())
        val entries = buffer.entries.toMutableList()
        val used = (queuedSongIds + entries.map { it.song.id }).toMutableSet()

        fun appendFrom(pool: List<Song>) {
            for (song in pool.filter { it.id !in used }.shuffled(random)) {
                if (upNextCount + entries.size >= maxTotal) break
                entries.add(QueueEntry(idProvider(), song))
                used.add(song.id)
            }
        }
        appendFrom(candidates)
        appendFrom(fallbackCandidates)

        // Small catalog: allow repeats rather than showing a shorter buffer.
        val allCandidates = (candidates + fallbackCandidates).distinctBy { it.id }
        val repeatPool = allCandidates.filter { it.id !in queuedSongIds }.ifEmpty { allCandidates }
        while (upNextCount + entries.size < maxTotal && repeatPool.isNotEmpty()) {
            entries.add(QueueEntry(idProvider(), repeatPool[random.nextInt(repeatPool.size)]))
        }
        return AfterQueueBuffer(
            mode = AfterQueueMode.AUTOPLAY,
            entries = entries,
            seedSongId = seedSongId ?: buffer.seedSongId
        )
    }

    fun rerollAutoplayBuffer(
        candidates: List<Song>,
        queuedSongIds: Set<String> = emptySet(),
        fallbackCandidates: List<Song> = emptyList(),
        seedSongId: String? = null,
        maxTotal: Int = AFTER_QUEUE_LIMIT,
        random: Random = Random.Default,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): AfterQueueBuffer = fillAutoplayBuffer(
        existing = null,
        upNextCount = 0,
        candidates = candidates,
        queuedSongIds = queuedSongIds,
        fallbackCandidates = fallbackCandidates,
        seedSongId = seedSongId,
        maxTotal = maxTotal,
        random = random,
        idProvider = idProvider
    )

    fun moveEntry(entries: List<QueueEntry>, instanceId: String, toIndex: Int): List<QueueEntry> {
        if (entries.isEmpty()) return entries
        val from = entries.indexOfFirst { it.instanceId == instanceId }
        if (from < 0) return entries
        val target = toIndex.coerceIn(0, entries.lastIndex)
        if (from == target) return entries
        val mutable = entries.toMutableList()
        val entry = mutable.removeAt(from)
        mutable.add(target, entry)
        return mutable
    }

    fun removeEntry(entries: List<QueueEntry>, instanceId: String): List<QueueEntry> =
        entries.filterNot { it.instanceId == instanceId }

    fun queueEndAction(
        repeatOne: Boolean,
        repeatAll: Boolean,
        autoPlay: Boolean
    ): QueueEndAction = when {
        repeatOne -> QueueEndAction.REPEAT_CURRENT
        repeatAll -> QueueEndAction.WRAP_CYCLE
        autoPlay -> QueueEndAction.ACTIVATE_AUTOPLAY
        else -> QueueEndAction.STOP
    }
}
