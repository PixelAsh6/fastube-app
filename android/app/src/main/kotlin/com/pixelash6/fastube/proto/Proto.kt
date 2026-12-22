package com.pixelash6.fastube.proto

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * FasTUBE relay wire protocol, v1: the Kotlin mirror of
 * crates/fastube-proto/src/lib.rs. One JSON frame per WebSocket message;
 * `t` discriminates the frame type. Field names stay snake_case on the
 * wire so both native implementations share the conformance vectors in
 * crates/fastube-proto/tests/vectors.
 */
const val PROTO_VERSION: Int = 1

/** Queue window carried in state frames (full queues are host-local). */
const val QUEUE_WINDOW: Int = 100

val protoJson: Json = Json {
    classDiscriminator = "t"
    ignoreUnknownKeys = true
}

@Serializable
enum class DeviceKind {
    @SerialName("pc") Pc,
    @SerialName("phone") Phone,
    @SerialName("watch") Watch,
    @SerialName("speaker") Speaker,
}

@Serializable
data class DeviceInfo(
    val id: String,
    val name: String,
    val kind: DeviceKind,
)

@Serializable
enum class Role {
    @SerialName("host") Host,
    @SerialName("guest") Guest,
    @SerialName("speaker") Speaker,
}

@Serializable
data class Perms(
    val control: Boolean = false,
    val add: Boolean = false,
    val pick: Boolean = false,
) {
    companion object {
        val EMPTY = Perms()
    }
}

@Serializable
data class Member(
    val device: DeviceInfo,
    val role: Role,
    val perms: Perms = Perms(),
)

@Serializable
enum class RoomMode {
    @SerialName("all_listening") AllListening,
    @SerialName("control_only") ControlOnly,
}

@Serializable
enum class RepeatMode {
    @SerialName("off") Off,
    @SerialName("one") One,
    @SerialName("all") All,
}

@Serializable
data class TrackRef(
    val video_id: String,
    val title: String,
    val artist: String,
    val duration_ms: Long,
)

/** Authoritative playback state, broadcast by the host. */
@Serializable
data class RoomState(
    val track: TrackRef? = null,
    val playing: Boolean,
    val position_ms: Long,
    val anchor_ms: Long,
    val queue: List<TrackRef> = emptyList(),
    val shuffle: Boolean = false,
    val repeat: RepeatMode = RepeatMode.Off,
    val mode: RoomMode = RoomMode.ControlOnly,
    val volume: Float = 1.0f,
)

@Serializable
sealed class Command {
    @Serializable
    @SerialName("play")
    object Play : Command()

    @Serializable
    @SerialName("pause")
    object Pause : Command()

    @Serializable
    @SerialName("seek")
    data class Seek(val position_ms: Long) : Command()

    @Serializable
    @SerialName("next")
    object Next : Command()

    @Serializable
    @SerialName("prev")
    object Prev : Command()

    @Serializable
    @SerialName("select")
    data class Select(val index: Int) : Command()

    @Serializable
    @SerialName("load")
    data class Load(val queue: List<TrackRef>) : Command()

    @Serializable
    @SerialName("shuffle")
    data class Shuffle(val on: Boolean) : Command()

    @Serializable
    @SerialName("repeat")
    data class Repeat(val mode: RepeatMode) : Command()

    @Serializable
    @SerialName("add")
    data class Add(val track: TrackRef) : Command()

    @Serializable
    @SerialName("play_next")
    data class PlayNext(val track: TrackRef) : Command()

    @Serializable
    @SerialName("move")
    data class Move(val from: Int, val to: Int) : Command()

    @Serializable
    @SerialName("remove")
    data class Remove(val index: Int) : Command()

    @Serializable
    @SerialName("volume")
    data class Volume(val value: Float) : Command()

    @Serializable
    @SerialName("set_mode")
    data class SetMode(val mode: RoomMode) : Command()

    @Serializable
    @SerialName("set_perms")
    data class SetPerms(val device_id: String, val perms: Perms) : Command()
}

@Serializable
data class Ping(val id: Int, val t1: Long)

@Serializable
data class Pong(val id: Int, val t1: Long, val t2: Long, val t3: Long)

@Serializable
data class Transfer(
    val target: String,
    val position_ms: Long,
    val epoch: Long,
)

@Serializable
sealed class Frame {
    /** Client -> relay, first message after open. */
    @Serializable
    @SerialName("hello")
    data class Hello(
        val room: String,
        val key: String,
        val device: DeviceInfo,
        val as_speaker: Boolean = false,
    ) : Frame()

    /** Relay -> client after a successful hello. */
    @Serializable
    @SerialName("welcome")
    data class Welcome(
        val you: DeviceInfo,
        val members: List<Member>,
        val epoch: Long,
    ) : Frame()

    /** Relay -> all; the member struct rides on the frame itself. */
    @Serializable
    @SerialName("member_joined")
    data class MemberJoined(
        val device: DeviceInfo,
        val role: Role,
        val perms: Perms = Perms(),
    ) : Frame()

    @Serializable
    @SerialName("member_left")
    data class MemberLeft(val device_id: String) : Frame()

    @Serializable
    @SerialName("room_closed")
    data class RoomClosed(val reason: String) : Frame()

    /** Host -> relay -> all: authoritative state snapshot. */
    @Serializable
    @SerialName("state")
    data class State(val state: RoomState) : Frame()

    /** Any member -> host: a command to execute. */
    @Serializable
    @SerialName("cmd")
    data class Cmd(
        val cmd: Command,
        val from: String? = null,
    ) : Frame()

    /** Command rejected; `to` addresses the device the relay routes to. */
    @Serializable
    @SerialName("reject")
    data class Reject(
        val cmd_t: String,
        val reason: String,
        val to: String? = null,
    ) : Frame()

    @Serializable
    @SerialName("ping")
    data class PingF(val id: Int, val t1: Long) : Frame()

    @Serializable
    @SerialName("pong")
    data class PongF(val id: Int, val t1: Long, val t2: Long, val t3: Long) : Frame()

    /** Connect: speaker hand-off negotiation. */
    @Serializable
    @SerialName("transfer")
    data class TransferF(
        val target: String,
        val position_ms: Long,
        val epoch: Long,
    ) : Frame()

    /** The target accepted a transfer and plays at the frozen position. */
    @Serializable
    @SerialName("transfer_ready")
    data class TransferReady(val epoch: Long) : Frame()
}

/** Decode one frame; unknown `t` values throw (mirror of the Rust side). */
fun decodeFrame(json: String): Frame = protoJson.decodeFromString(Frame.serializer(), json)

/** Encode one frame to its wire form. */
fun encodeFrame(frame: Frame): String = protoJson.encodeToString(Frame.serializer(), frame)
