package com.pixelash6.fastube

import com.pixelash6.fastube.proto.TrackRef
import com.pixelash6.fastube.proto.RoomState
import com.pixelash6.fastube.sync.ClockSync
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Mirrors the Rust clock.rs expectations. */
class ClockSyncTest {
    @Test fun notReadyBeforeThreeSamples() {
        val c = ClockSync()
        val (id, t1) = c.nextPing(1_000)
        c.onPong(id, t1, t1 + 5, t1 + 6, 1_010)
        assertFalse(c.ready())
    }

    @Test fun offsetFromQuickestRtt() {
        val c = ClockSync()
        // host clock runs 10 ms ahead of ours: replies are stamped at
        // t2 = t1 + delay + 10; replies travel `delay` each way
        fun burst(startT1: Long, networkDelay: Long) {
            val (id, t1) = c.nextPing(startT1)
            val t2 = t1 + 10 + networkDelay
            val t3 = t2 + 1
            c.onPong(id, t1, t2, t3, startT1 + networkDelay + 1)
        }
        burst(1_000, 20) // rtt 21
        burst(2_000, 5)  // rtt 6  <- quickest wins
        burst(3_000, 40) // rtt 41
        assertTrue(c.ready())
        assertEquals(12.5, c.offsetMs()!!, 0.001)
    }

    @Test fun resetClearsSamples() {
        val c = ClockSync()
        repeat(3) { i ->
            val (id, t1) = c.nextPing(i * 100L)
            c.onPong(id, t1, t1, t1 + 1, i * 100L + 1)
        }
        assertTrue(c.ready())
        c.reset()
        assertFalse(c.ready())
    }

    @Test fun derivePositionAdvancesWhilePlaying() {
        val c = ClockSync()
        val state = RoomState(
            track = TrackRef("v", "t", "a", 200_000),
            playing = true,
            position_ms = 60_000,
            anchor_ms = 1_000_000,
        )
        // clock offset -20: our clock reads 20 ms behind the host's
        val pos = c.derivePositionMs(state, 1_000_050, -20.0)
        assertEquals(60_030L, pos)
    }

    @Test fun derivePositionFreezesWhenPaused() {
        val c = ClockSync()
        val state = RoomState(
            track = TrackRef("v", "t", "a", 200_000),
            playing = false,
            position_ms = 42_000,
            anchor_ms = 1_000_000,
        )
        assertEquals(42_000L, c.derivePositionMs(state, 1_000_500, 0.0))
    }

    @Test fun derivePositionClampsToTrack() {
        val c = ClockSync()
        val state = RoomState(
            track = TrackRef("v", "t", "a", 100_000),
            playing = true,
            position_ms = 99_000,
            anchor_ms = 1_000_000,
        )
        assertEquals(100_000L, c.derivePositionMs(state, 1_100_000, 0.0))
    }
}
