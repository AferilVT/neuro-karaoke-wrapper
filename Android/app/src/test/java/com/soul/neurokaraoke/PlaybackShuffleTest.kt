package com.soul.neurokaraoke

import com.soul.neurokaraoke.data.util.PlaybackShuffle
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class PlaybackShuffleTest {

    private fun order(count: Int = 20, current: Int = 0, seed: Int = 42) =
        PlaybackShuffle.freshOrder(count, current, Random(seed))

    @Test
    fun freshOrder_starts_with_current_and_covers_every_index() {
        for (current in listOf(0, 4, 19)) {
            val result = order(current = current)
            assertEquals(20, result.size)
            assertEquals(current, result[0])
            assertEquals((0 until 20).toSet(), result.toSet())
        }
    }

    @Test
    fun freshOrder_handles_single_item_and_seeds() {
        assertArrayEquals(intArrayOf(0), order(count = 1, seed = 1))
        assertArrayEquals(order(seed = 7), order(seed = 7))
        assertFalse(order(seed = 1).contentEquals(order(seed = 2)))
        assertTrue(order(seed = 1).drop(1) != (1 until 20).toList())
    }

    @Test
    fun permutation_does_not_require_a_particular_first_index() {
        assertTrue(PlaybackShuffle.isPermutation(intArrayOf(2, 0, 1), 3))
        assertFalse(PlaybackShuffle.isPermutation(intArrayOf(0, 0, 1), 3))
        assertFalse(PlaybackShuffle.isPermutation(intArrayOf(0, 1), 3))
        assertFalse(PlaybackShuffle.isPermutation(null, 3))
    }

    @Test
    fun valid_order_accepts_only_complete_permutations_starting_at_first() {
        assertTrue(PlaybackShuffle.isValidOrder(order(count = 10, current = 4, seed = 3), 10, 4))
        assertFalse(PlaybackShuffle.isValidOrder(null, 3, 0))
        assertFalse(PlaybackShuffle.isValidOrder(intArrayOf(0, 1), 3, 0))
        assertFalse(PlaybackShuffle.isValidOrder(intArrayOf(1, 0, 2), 3, 0))
        assertFalse(PlaybackShuffle.isValidOrder(intArrayOf(0, 0, 2), 3, 0))
        assertFalse(PlaybackShuffle.isValidOrder(intArrayOf(0, 1, 3), 3, 0))
    }
}
