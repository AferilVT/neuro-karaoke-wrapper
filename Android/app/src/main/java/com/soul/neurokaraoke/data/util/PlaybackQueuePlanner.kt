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
    val shuffleOrder: List<Int>? = null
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

    data class SimilarCandidates(
        val songs: List<Song>,
        val weights: Map<String, Int>
    )

    /**
     * Combines similar-song lists into unique candidates with a weight equal to
     * the number of source lists each song appears in.
     */
    fun mergeSimilarCandidates(similarLists: List<List<Song>>): SimilarCandidates {
        val songsById = LinkedHashMap<String, Song>()
        val weights = LinkedHashMap<String, Int>()
        for (list in similarLists) {
            for (song in list.distinctBy { it.id }) {
                if (song.id !in songsById) songsById[song.id] = song
                weights[song.id] = (weights[song.id] ?: 0) + 1
            }
        }
        return SimilarCandidates(songsById.values.toList(), weights)
    }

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
     * When [candidateWeights] is set, preferred picks are sampled proportionally
     * to each song's overlap count. Existing picks are kept; explicit queue picks
     * are not re-added.
     */
    fun fillAutoplayBuffer(
        existing: AfterQueueBuffer?,
        upNextCount: Int,
        candidates: List<Song>,
        queuedSongIds: Set<String> = emptySet(),
        fallbackCandidates: List<Song> = emptyList(),
        candidateWeights: Map<String, Int> = emptyMap(),
        maxTotal: Int = AFTER_QUEUE_LIMIT,
        random: Random = Random.Default,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): AfterQueueBuffer {
        val buffer = existing?.takeIf { it.mode == AfterQueueMode.AUTOPLAY }
            ?: AfterQueueBuffer(AfterQueueMode.AUTOPLAY, emptyList())
        val entries = buffer.entries.toMutableList()
        val used = (queuedSongIds + entries.map { it.song.id }).toMutableSet()

        fun appendFrom(pool: List<Song>, weighted: Boolean = false) {
            val available = pool.filter { it.id !in used }.distinctBy { it.id }.toMutableList()
            while (upNextCount + entries.size < maxTotal && available.isNotEmpty()) {
                val song = if (weighted) {
                    pickWeighted(available, candidateWeights, random)
                } else {
                    available[random.nextInt(available.size)]
                }
                available.remove(song)
                entries.add(QueueEntry(idProvider(), song))
                used.add(song.id)
            }
        }
        appendFrom(candidates, weighted = candidateWeights.isNotEmpty())
        appendFrom(fallbackCandidates)

        // Small catalog: allow repeats rather than showing a shorter buffer.
        val allCandidates = (candidates + fallbackCandidates).distinctBy { it.id }
        val repeatPool = allCandidates.filter { it.id !in queuedSongIds }.ifEmpty { allCandidates }
        while (upNextCount + entries.size < maxTotal && repeatPool.isNotEmpty()) {
            entries.add(QueueEntry(idProvider(), repeatPool[random.nextInt(repeatPool.size)]))
        }
        return AfterQueueBuffer(AfterQueueMode.AUTOPLAY, entries)
    }

    fun rerollAutoplayBuffer(
        candidates: List<Song>,
        queuedSongIds: Set<String> = emptySet(),
        fallbackCandidates: List<Song> = emptyList(),
        candidateWeights: Map<String, Int> = emptyMap(),
        maxTotal: Int = AFTER_QUEUE_LIMIT,
        random: Random = Random.Default,
        idProvider: () -> String = { UUID.randomUUID().toString() }
    ): AfterQueueBuffer = fillAutoplayBuffer(
        existing = null,
        upNextCount = 0,
        candidates = candidates,
        queuedSongIds = queuedSongIds,
        fallbackCandidates = fallbackCandidates,
        candidateWeights = candidateWeights,
        maxTotal = maxTotal,
        random = random,
        idProvider = idProvider
    )

    private fun pickWeighted(
        available: List<Song>,
        weights: Map<String, Int>,
        random: Random
    ): Song {
        val total = available.sumOf { (weights[it.id] ?: 1).coerceAtLeast(1) }
        var roll = random.nextInt(total)
        for (song in available) {
            val weight = (weights[song.id] ?: 1).coerceAtLeast(1)
            if (roll < weight) return song
            roll -= weight
        }
        return available.last()
    }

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
