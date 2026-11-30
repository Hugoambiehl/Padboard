package io.github.hugoambiehl.padboard.protocol

/**
 * A binary message of the second screen's stream connection, mirrored by hand
 * from `crates/protocol/src/screen.rs` (`StreamFrame`), checked against the
 * shared vectors (`fixtures/vectors/stream.json`). Big-endian:
 *
 * - video (PC → tablet): `01`, flags (`01` = key frame), capture time µs
 *   (u64), access unit;
 * - ack (tablet → PC): `02`, capture time µs (u64), decode time µs (u32);
 * - key frame request (tablet → PC): `03`;
 * - touch (tablet → PC): `04`, action (`00` down, `01` move, `02` up,
 *   `03` cancel; unknown = cancel), finger (u8), x (u16), y (u16) on the
 *   picture from 0 to 65535, age µs (u32) of the touch when sent;
 * - notice (PC → tablet): `05`, notice (`00` none, `01` display gone;
 *   unknown = none), sent when it changes.
 */
sealed class StreamFrame {
    /** [data] is a view on the received bytes from [offset], [length] long. */
    class Video(val keyFrame: Boolean, val captureUs: ULong, val data: ByteArray, val offset: Int, val length: Int) :
        StreamFrame()

    data class Ack(val captureUs: ULong, val decodeUs: UInt) : StreamFrame()

    data object KeyFrameRequest : StreamFrame()

    /** What a finger did. */
    enum class TouchAction(val byte: Byte) { Down(0), Move(1), Up(2), Cancel(3) }

    data class Touch(val action: TouchAction, val finger: Int, val x: Int, val y: Int, val ageUs: UInt) :
        StreamFrame()

    /** What the PC says about the picture, shown over it until the next one. */
    enum class Notice(val byte: Byte) {
        /** Nothing (clears the previous notice). */
        None(0),

        /** The screen shown was disconnected on the PC; it comes back by itself. */
        DisplayGone(1)
    }

    data class NoticeFrame(val notice: Notice) : StreamFrame()

    fun encode(): ByteArray = when (this) {
        is Video -> {
            val out = ByteArray(VIDEO_HEADER + length)
            out[0] = VIDEO
            out[1] = if (keyFrame) KEY_FRAME else 0
            putLong(out, 2, captureUs)
            data.copyInto(out, VIDEO_HEADER, offset, offset + length)
            out
        }
        is Ack -> {
            val out = ByteArray(ACK_SIZE)
            out[0] = ACK
            putLong(out, 1, captureUs)
            putInt(out, 9, decodeUs)
            out
        }
        KeyFrameRequest -> byteArrayOf(KEY_FRAME_REQUEST)
        is Touch -> {
            val out = ByteArray(TOUCH_SIZE)
            out[0] = TOUCH
            out[1] = action.byte
            out[2] = finger.toByte()
            putShort(out, 3, x)
            putShort(out, 5, y)
            putInt(out, 7, ageUs)
            out
        }
        is NoticeFrame -> byteArrayOf(NOTICE, notice.byte)
    }

    /** Why a message was not read. */
    enum class Error { Empty, UnknownKind, Truncated }

    /** The outcome of [decode]: a frame, or why there is none. */
    sealed class Decoded {
        data class Frame(val frame: StreamFrame) : Decoded()

        data class Refused(val error: Error) : Decoded()
    }

    companion object {
        /** Path of the stream connection (`STREAM_PATH` in crates/protocol). */
        const val PATH = "/stream"

        /** Header carrying the offer's ticket (`STREAM_TICKET_HEADER` in crates/protocol). */
        const val TICKET_HEADER = "x-padboard-ticket"

        private const val VIDEO: Byte = 1
        private const val ACK: Byte = 2
        private const val KEY_FRAME_REQUEST: Byte = 3
        private const val TOUCH: Byte = 4
        private const val NOTICE: Byte = 5
        private const val TOUCH_SIZE = 11
        private const val KEY_FRAME: Byte = 1
        private const val VIDEO_HEADER = 10
        private const val ACK_SIZE = 13

        /** Reads a message; bytes after an ack's fields are ignored. */
        fun decode(bytes: ByteArray): Decoded {
            if (bytes.isEmpty()) return Decoded.Refused(Error.Empty)
            return when (bytes[0]) {
                VIDEO ->
                    if (bytes.size < VIDEO_HEADER) {
                        Decoded.Refused(Error.Truncated)
                    } else {
                        Decoded.Frame(
                            Video(
                                keyFrame = bytes[1].toInt() and KEY_FRAME.toInt() != 0,
                                captureUs = getLong(bytes, 2),
                                data = bytes,
                                offset = VIDEO_HEADER,
                                length = bytes.size - VIDEO_HEADER
                            )
                        )
                    }
                ACK ->
                    if (bytes.size < ACK_SIZE) {
                        Decoded.Refused(Error.Truncated)
                    } else {
                        Decoded.Frame(Ack(getLong(bytes, 1), getLong(bytes, 9, 4).toUInt()))
                    }
                KEY_FRAME_REQUEST -> Decoded.Frame(KeyFrameRequest)
                TOUCH ->
                    if (bytes.size < TOUCH_SIZE) {
                        Decoded.Refused(Error.Truncated)
                    } else {
                        Decoded.Frame(
                            Touch(
                                action = TouchAction.entries.firstOrNull { it.byte == bytes[1] } ?: TouchAction.Cancel,
                                finger = bytes[2].toInt() and 0xff,
                                x = getLong(bytes, 3, 2).toInt(),
                                y = getLong(bytes, 5, 2).toInt(),
                                ageUs = getLong(bytes, 7, 4).toUInt()
                            )
                        )
                    }
                NOTICE ->
                    if (bytes.size < 2) {
                        Decoded.Refused(Error.Truncated)
                    } else {
                        Decoded.Frame(NoticeFrame(Notice.entries.firstOrNull { it.byte == bytes[1] } ?: Notice.None))
                    }
                else -> Decoded.Refused(Error.UnknownKind)
            }
        }

        private fun putLong(out: ByteArray, at: Int, value: ULong) {
            for (i in 0 until 8) out[at + i] = (value shr (56 - 8 * i)).toByte()
        }

        private fun putShort(out: ByteArray, at: Int, value: Int) {
            out[at] = (value shr 8).toByte()
            out[at + 1] = value.toByte()
        }

        private fun putInt(out: ByteArray, at: Int, value: UInt) {
            for (i in 0 until 4) out[at + i] = (value shr (24 - 8 * i)).toByte()
        }

        private fun getLong(bytes: ByteArray, at: Int, size: Int = 8): ULong {
            var value = 0uL
            for (i in 0 until size) value = (value shl 8) or (bytes[at + i].toULong() and 0xffuL)
            return value
        }
    }
}
