package com.soul.neurokaraoke

import com.soul.neurokaraoke.data.model.Song
import com.soul.neurokaraoke.data.util.AfterQueueMode
import com.soul.neurokaraoke.data.util.PlaybackQueuePlanner
import com.soul.neurokaraoke.data.util.QueueEndAction
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackQueuePlannerTest {

    private fun song(id: String) = Song(id = id, title = id, artist = "A", coverUrl = "")

    private fun counter(): () -> String {
        var next = 0
        return { "e${next++}" }
    }

    @Test
    fun entriesForDuplicatesGetDistinctInstanceIds() {
        val entries = PlaybackQueuePlanner.entriesFor(
            listOf(song("a"), song("a"), song("b")),
            counter()
        )
        assertEquals(listOf("e0", "e1", "e2"), entries.map { it.instanceId })
        assertEquals(listOf("a", "a", "b"), entries.map { it.song.id })
    }

    @Test
    fun repeatCycleBufferUsesValidShuffleOrder() {
        val queue = PlaybackQueuePlanner.entriesFor(listOf(song("a"), song("b"), song("c")), counter())
        val buffer = PlaybackQueuePlanner.repeatCycleBuffer(queue, listOf(2, 0, 1))
        assertEquals(AfterQueueMode.REPEAT_CYCLE_SHUFFLED, buffer.mode)
        assertEquals(listOf("c", "a", "b"), buffer.entries.map { it.song.id })
        assertEquals(listOf(2, 0, 1), buffer.shuffleOrder)

        val plain = PlaybackQueuePlanner.repeatCycleBuffer(queue, listOf(0, 0, 1))
        assertEquals(AfterQueueMode.REPEAT_CYCLE, plain.mode)
        assertNull(plain.shuffleOrder)
    }

    @Test
    fun repeatCycleBufferCoversEveryQueueEntry() {
        val queue = PlaybackQueuePlanner.entriesFor(
            listOf(song("a"), song("a"), song("b")),
            counter()
        )
        val buffer = PlaybackQueuePlanner.repeatCycleBuffer(queue, listOf(1, 2, 0))
        assertEquals(3, buffer.entries.size)
        assertEquals(queue.toSet(), buffer.entries.toSet())
        assertEquals(listOf("e1", "e2", "e0"), buffer.entries.map { it.instanceId })
    }

    @Test
    fun autoplayFillRespectsInvariantAndKeepsExistingPicks() {
        val existing = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 3,
            candidates = (1..20).map { song("s$it") },
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(7, existing.entries.size)
        assertEquals(AfterQueueMode.AUTOPLAY, existing.mode)

        // Queue grows: existing picks must stay untouched.
        val grown = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = existing,
            upNextCount = 5,
            candidates = (1..20).map { song("s$it") },
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(existing.entries, grown.entries)
        assertEquals(12, 5 + grown.entries.size)
    }

    @Test
    fun autoplayFillKeepsExistingPicksWhenQueueExceedsLimit() {
        val existing = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 4,
            candidates = (1..20).map { song("s$it") },
            random = Random(1),
            idProvider = counter()
        )
        val beyondLimit = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = existing,
            upNextCount = 12,
            candidates = (1..20).map { song("s$it") },
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(existing.entries, beyondLimit.entries)
        assertEquals(AfterQueueMode.AUTOPLAY, beyondLimit.mode)
    }

    @Test
    fun autoplayFillPrefersSimilarSongsBeforeFallback() {
        val similar = (1..3).map { song("similar$it") }
        val fallback = (1..20).map { song("fallback$it") }
        val buffer = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 0,
            candidates = similar,
            fallbackCandidates = fallback,
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(10, buffer.entries.size)
        assertTrue(buffer.entries.take(3).all { it.song.id.startsWith("similar") })
        assertTrue(buffer.entries.drop(3).all { it.song.id.startsWith("fallback") })
    }

    @Test
    fun autoplayFillKeepsExistingPicksAndTopsUpWithNewCandidates() {
        val initial = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 3,
            candidates = listOf(song("a"), song("b")),
            maxTotal = 5,
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(2, initial.entries.size)

        val toppedUp = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = initial,
            upNextCount = 2,
            candidates = listOf(song("new1"), song("new2")),
            maxTotal = 5,
            random = Random(1),
            idProvider = counter()
        )
        assertEquals(3, toppedUp.entries.size)
        assertEquals(initial.entries, toppedUp.entries.take(2))
        assertTrue(toppedUp.entries[2].song.id in setOf("new1", "new2"))
    }

    @Test
    fun autoplayFillFillsToTotalAndExcludesQueuedSongs() {
        val queued = setOf("s1", "s2")
        val buffer = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 4,
            candidates = (1..6).map { song("s$it") },
            queuedSongIds = queued,
            random = Random(2),
            idProvider = counter()
        )
        assertEquals(10, 4 + buffer.entries.size)
        assertTrue(buffer.entries.none { it.song.id in queued })
        assertEquals(6, buffer.entries.map { it.instanceId }.toSet().size)

        val full = PlaybackQueuePlanner.fillAutoplayBuffer(
            existing = null,
            upNextCount = 0,
            candidates = (1..20).map { song("s$it") },
            random = Random(3),
            idProvider = counter()
        )
        assertEquals(10, full.entries.size)
    }

    @Test
    fun moveAndRemoveTargetInstanceIds() {
        val entries = PlaybackQueuePlanner.entriesFor(
            listOf(song("a"), song("a"), song("b")),
            counter()
        )
        val moved = PlaybackQueuePlanner.moveEntry(entries, "e0", 2)
        assertEquals(listOf("e1", "e2", "e0"), moved.map { it.instanceId })
        val removed = PlaybackQueuePlanner.removeEntry(moved, "e1")
        assertEquals(listOf("e2", "e0"), removed.map { it.instanceId })
        assertNotNull(removed)
    }

    @Test
    fun mergeSimilarCandidatesWeightsOverlapAcrossSourceLists() {
        val shared = song("shared")
        val a = song("a")
        val b = song("b")
        val merged = PlaybackQueuePlanner.mergeSimilarCandidates(
            listOf(
                listOf(shared, a, shared),
                listOf(shared, b),
                listOf(shared, a)
            )
        )
        assertEquals(3, merged.songs.size)
        assertEquals(3, merged.weights["shared"])
        assertEquals(2, merged.weights["a"])
        assertEquals(1, merged.weights["b"])
    }

    @Test
    fun weightedAutoplayPicksHigherOverlapSongsMoreOften() {
        val shared = song("shared")
        val rare = song("rare")
        var sharedPicks = 0
        var rarePicks = 0
        for (seed in 0 until 100) {
            val buffer = PlaybackQueuePlanner.fillAutoplayBuffer(
                existing = null,
                upNextCount = 9,
                candidates = listOf(shared, rare),
                candidateWeights = mapOf("shared" to 9, "rare" to 1),
                maxTotal = 10,
                random = Random(seed),
                idProvider = counter()
            )
            assertEquals(1, buffer.entries.size)
            if (buffer.entries[0].song.id == "shared") sharedPicks++ else rarePicks++
        }
        assertTrue(sharedPicks > rarePicks)
    }

    @Test
    fun queueEndActionCoversModes() {
        assertEquals(QueueEndAction.REPEAT_CURRENT, PlaybackQueuePlanner.queueEndAction(true, false, true))
        assertEquals(QueueEndAction.WRAP_CYCLE, PlaybackQueuePlanner.queueEndAction(false, true, true))
        assertEquals(QueueEndAction.ACTIVATE_AUTOPLAY, PlaybackQueuePlanner.queueEndAction(false, false, true))
        assertEquals(QueueEndAction.STOP, PlaybackQueuePlanner.queueEndAction(false, false, false))
    }
}
