package com.pixelash6.fastube.sync

import com.pixelash6.fastube.proto.RoomState
import kotlin.math.abs
import kotlin.math.sqrt

/**
 * 5-ping clock sync, quickest RTT wins: the Kotlin mirror of
 * crates/fastube-sync/src/clock.rs. Offset = ((t2 - t1) + (t3 - t4)) / 2
 * in host-time milliseconds; jitter = stddev of the quickest half.
 */
class ClockSync(
    /** Pings per burst; five covers a second of jitter. */
    private val pingsPerBurst: Int = 5,
) {
    data class Sample(val offsetMs: Double, val rttMs: Double)

    private var nextId = 0
    private var sentAt = mutableMapOf<Int, Long>()
    private val samples = mutableListOf<Sample>()

    /** The next ping to put on the wire, stamped with the local clock. */
    fun nextPing(nowMs: Long): Pair<Int, Long> {
        val id = nextId++
        sentAt[id] = nowMs
        return id to nowMs
    }

    /** Feed a pong together with the local receive time t4. */
    fun onPong(id: Int, t1: Long, t2: Long, t3: Long, t4LocalMs: Long) {
        val sent = sentAt.remove(id) ?: return
        val rtt = (t4LocalMs - sent).toDouble().coerceAtLeast(0.0)
        val offset = ((t2 - t1).toDouble() + (t3 - t4LocalMs).toDouble()) / 2.0
        samples.add(Sample(offset, rtt))
    }

    /** Enough samples for a trustworthy offset. */
    fun ready(): Boolean = samples.size >= 3

    /** Offset of the sample with the quickest round trip. */
    fun offsetMs(): Double? = best()?.offsetMs

    /** Stddev of the quickest half of the samples. */
    fun jitterMs(): Double? {
        if (samples.size < 2) return null
        val sorted = samples.sortedBy { it.rttMs }
        val half = sorted.take((sorted.size + 1) / 2)
        val mean = half.map { it.offsetMs }.average()
        val variance = half.sumOf { (it.offsetMs - mean) * (it.offsetMs - mean) } / half.size
        return sqrt(variance)
    }

    private fun best(): Sample? = samples.minByOrNull { it.rttMs }

    /**
     * Host position moved into local time. Playing tracks advance from
     * `anchor_ms`; paused ones sit exactly at `position_ms`. Offset corrects
     * the two clocks; the result never leaves the track.
     */
    fun derivePositionMs(state: RoomState, nowLocalMs: Long, offsetMs: Double): Long {
        val trackMs = state.track?.duration_ms ?: 0L
        val raw = if (state.playing) {
            state.position_ms + (nowLocalMs + offsetMs - state.anchor_ms)
        } else {
            state.position_ms.toDouble()
        }
        return raw.toLong().coerceIn(0L, trackMs)
    }

    /** |offset| sanity band, used to drop bursts measured across a suspend. */
    fun plausible(maxAbsMs: Double = 5000.0): Boolean =
        ready() && abs(offsetMs()!!) < maxAbsMs

    /** Clear measured samples (new burst). */
    fun reset() {
        samples.clear()
        sentAt.clear()
    }

    fun sampleCount(): Int = samples.size
}
