package com.soul.neurokaraoke.data.util

import kotlin.random.Random

/** Helpers for building and validating playback shuffle orders. */
object PlaybackShuffle {

    /** Returns a permutation of `0 until count` with [current] first. */
    fun freshOrder(count: Int, current: Int, random: Random = Random.Default): IntArray {
        require(count > 0 && current in 0 until count) { "Invalid shuffle order parameters" }
        val rest = (0 until count).filter { it != current }.shuffled(random)
        return intArrayOf(current, *rest.toIntArray())
    }

    /** True when [order] is a complete permutation of `0 until count` starting at [first]. */
    fun isValidOrder(order: IntArray?, count: Int, first: Int): Boolean =
        isPermutation(order, count) && order!![0] == first

    /** True when [order] is a complete permutation of `0 until count`. */
    fun isPermutation(order: IntArray?, count: Int): Boolean =
        order != null &&
            count > 0 &&
            order.size == count &&
            order.all { it in 0 until count } &&
            order.toSet().size == count
}
