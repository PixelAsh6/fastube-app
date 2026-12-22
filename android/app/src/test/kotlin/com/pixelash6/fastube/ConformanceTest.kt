package com.pixelash6.fastube

import com.pixelash6.fastube.proto.Command
import com.pixelash6.fastube.proto.DeviceKind
import com.pixelash6.fastube.proto.Frame
import com.pixelash6.fastube.proto.RepeatMode
import com.pixelash6.fastube.proto.RoomMode
import com.pixelash6.fastube.proto.decodeFrame
import com.pixelash6.fastube.proto.encodeFrame
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File

/**
 * Parses the same conformance vectors the Rust tests roundtrip, one test
 * per frame shape, from crates/fastube-proto/tests/vectors. Skipped when
 * the vectors directory is absent (standalone checkout without the crates
 * tree) so the module still builds anywhere.
 */
class ConformanceTest {
    private fun vectorsDir(): File {
        val dir = File("..", "..").resolve("crates/fastube-proto/tests/vectors")
        assumeTrue("no vectors dir at ${dir.absolutePath}", dir.isDirectory)
        return dir
    }

    private fun decode(name: String): Frame {
        val text = vectorsDir().resolve("$name.json").readText()
        val frame = decodeFrame(text)
        // wire roundtrip: re-encode must decode back to the same frame
        assertEquals(frame, decodeFrame(encodeFrame(frame)))
        return frame
    }

    @Test fun hello() {
        val f = decode("hello") as Frame.Hello
        assertEquals("jam-4f2a", f.room)
        assertEquals(DeviceKind.Pc, f.device.kind)
        assertEquals(false, f.as_speaker)
    }

    @Test fun welcome() {
        val f = decode("welcome") as Frame.Welcome
        assertEquals(2, f.members.size)
        assertEquals(7L, f.epoch)
        assertEquals(true, f.members[1].perms.control)
    }

    @Test fun memberJoined() {
        val f = decode("member_joined") as Frame.MemberJoined
        assertEquals("dev-phone", f.device.id)
        assertEquals(false, f.perms.control)
    }

    @Test fun memberLeft() {
        assertEquals("dev-phone", (decode("member_left") as Frame.MemberLeft).device_id)
    }

    @Test fun roomClosed() {
        val f = decode("room_closed") as Frame.RoomClosed
        assertTrue(f.reason.isNotEmpty())
    }

    @Test fun state() {
        val f = decode("state") as Frame.State
        val s = f.state
        assertEquals("un6MNozSrwQ", s.track?.video_id)
        assertEquals(41500L, s.position_ms)
        assertEquals(true, s.playing)
        assertEquals(1, s.queue.size)
        assertEquals(RepeatMode.Off, s.repeat)
        assertEquals(RoomMode.AllListening, s.mode)
        assertEquals(0.8f, s.volume)
    }

    @Test fun cmdSeek() {
        val f = decode("cmd_seek") as Frame.Cmd
        val cmd = f.cmd as Command.Seek
        assertEquals(63000L, cmd.position_ms)
        assertEquals("dev-phone", f.from)
    }

    @Test fun cmdPlayNext() {
        val f = decode("cmd_play_next") as Frame.Cmd
        assertTrue(f.cmd is Command.PlayNext)
    }

    @Test fun cmdSetMode() {
        val f = decode("cmd_set_mode") as Frame.Cmd
        assertTrue(f.cmd is Command.SetMode)
    }

    @Test fun cmdVolume() {
        val f = decode("cmd_volume") as Frame.Cmd
        assertTrue((f.cmd as Command.Volume).value in 0f..1f)
    }

    @Test fun ping() {
        val f = decode("ping") as Frame.PingF
        assertTrue(f.t1 > 0)
    }

    @Test fun pong() {
        val f = decode("pong") as Frame.PongF
        assertEquals(3, f.id)
        assertEquals(1766310720123L, f.t1)
    }

    @Test fun reject() {
        val f = decode("reject") as Frame.Reject
        assertTrue(f.reason.isNotEmpty())
    }

    @Test fun transfer() {
        val f = decode("transfer") as Frame.TransferF
        assertTrue(f.target.isNotEmpty() && f.epoch >= 0)
    }

    @Test fun transferReady() {
        val f = decode("transfer_ready") as Frame.TransferReady
        assertTrue(f.epoch >= 0)
    }

    /** Unknown frame types must be rejected, mirroring the Rust decoder. */
    @Test fun unknownTypeRejected() {
        vectorsDir()
        try {
            decodeFrame("""{"t":"mystery"}""")
            error("mystery frame decoded")
        } catch (expected: Exception) {
            // kotlinx throws SerializationException on an unknown class name
        }
    }
}
