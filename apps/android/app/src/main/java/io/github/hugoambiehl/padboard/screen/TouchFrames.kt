package io.github.hugoambiehl.padboard.screen

import io.github.hugoambiehl.padboard.kiosk.inKioskExitCorner
import io.github.hugoambiehl.padboard.protocol.StreamFrame
import io.github.hugoambiehl.padboard.protocol.StreamFrame.TouchAction

/**
 * The second screen's touches as stream messages (#20, step 3): the PC
 * turns them into mouse gestures; the tablet only reports where its
 * fingers are on the picture (0 to 65535 on each axis, clamped to it).
 *
 * A finger that goes down in the kiosk exit corner is never reported, nor
 * anything it does afterwards: the corner's 5 s hold must never hold the
 * PC's mouse button. Fingers are numbered 0, 1, 2… (lowest free number).
 * Main thread only.
 */
class TouchFrames(private val cornerPx: Float) {
    /** The screen (the touches' coordinates) and the picture inside it. */
    private var screenWidth = 0f
    private var screenHeight = 0f
    private var pictureLeft = 0f
    private var pictureTop = 0f
    private var pictureWidth = 1f
    private var pictureHeight = 1f

    private val fingers = HashMap<Long, Int>()
    private val ignored = HashSet<Long>()

    enum class Kind { Down, Move, Up, Cancel }

    /** The screen is [width] × [height]; the picture, of [ratio] (w / h), fits in its middle. */
    fun layout(width: Float, height: Float, ratio: Float) {
        screenWidth = width
        screenHeight = height
        if (width <= 0f || height <= 0f || ratio <= 0f) return
        if (width / height > ratio) {
            pictureHeight = height
            pictureWidth = height * ratio
        } else {
            pictureWidth = width
            pictureHeight = width / ratio
        }
        pictureLeft = (width - pictureWidth) / 2f
        pictureTop = (height - pictureHeight) / 2f
    }

    /** Pointer [id] did [kind] at ([x], [y]) on the screen, [ageUs] ago; the message to send, if any. */
    fun onEvent(id: Long, kind: Kind, x: Float, y: Float, ageUs: UInt): StreamFrame.Touch? {
        val finger =
            when (kind) {
                Kind.Down -> {
                    if (inKioskExitCorner(x, y, screenWidth, screenHeight, cornerPx)) {
                        ignored += id
                        return null
                    }
                    ((0..MAX_FINGER).firstOrNull { it !in fingers.values } ?: return null).also { fingers[id] = it }
                }
                Kind.Move -> fingers[id] ?: return null
                Kind.Up, Kind.Cancel -> {
                    ignored -= id
                    fingers.remove(id) ?: return null
                }
            }
        val action =
            when (kind) {
                Kind.Down -> TouchAction.Down
                Kind.Move -> TouchAction.Move
                Kind.Up -> TouchAction.Up
                Kind.Cancel -> TouchAction.Cancel
            }
        return StreamFrame.Touch(
            action,
            finger,
            scale(x - pictureLeft, pictureWidth),
            scale(y - pictureTop, pictureHeight),
            ageUs
        )
    }

    private fun scale(offset: Float, length: Float): Int = ((offset / length).coerceIn(0f, 1f) * MAX_POSITION).toInt()

    private companion object {
        const val MAX_POSITION = 65535f
        const val MAX_FINGER = 9
    }
}
