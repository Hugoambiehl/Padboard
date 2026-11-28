package io.github.hugoambiehl.padboard.screen

import io.github.hugoambiehl.padboard.protocol.StreamFrame
import io.github.hugoambiehl.padboard.protocol.StreamFrame.TouchAction
import io.github.hugoambiehl.padboard.screen.TouchFrames.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TouchFramesTest {
    /** The SM-T580 (1920 × 1200 px), the corner 60 px (40 dp). */
    private val frames = TouchFrames(cornerPx = 60f).apply { layout(1920f, 1200f, 1728f / 1080f) }

    @Test
    fun positionsAreOnThePicture() {
        assertEquals(
            StreamFrame.Touch(TouchAction.Down, 0, 32767, 32767, 1500u),
            frames.onEvent(7, Kind.Down, 960f, 600f, 1500u)
        )
        assertEquals(
            StreamFrame.Touch(TouchAction.Move, 0, 65535, 0, 0u),
            frames.onEvent(7, Kind.Move, 1920f, 0f, 0u)
        )
        assertEquals(TouchAction.Up, frames.onEvent(7, Kind.Up, 1920f, 0f, 0u)?.action)
    }

    @Test
    fun fingersGetTheLowestFreeNumber() {
        assertEquals(0, frames.onEvent(100, Kind.Down, 500f, 500f, 0u)?.finger)
        assertEquals(1, frames.onEvent(101, Kind.Down, 600f, 500f, 0u)?.finger)
        frames.onEvent(100, Kind.Up, 500f, 500f, 0u)
        assertEquals(0, frames.onEvent(102, Kind.Down, 700f, 500f, 0u)?.finger)
        assertEquals(1, frames.onEvent(101, Kind.Move, 650f, 500f, 0u)?.finger)
    }

    @Test
    fun aFingerDownInTheKioskCornerIsNeverReported() {
        assertNull(frames.onEvent(5, Kind.Down, 20f, 1190f, 0u))
        assertNull(frames.onEvent(5, Kind.Move, 400f, 600f, 0u))
        assertNull(frames.onEvent(5, Kind.Up, 400f, 600f, 0u))
        // Just outside it: reported.
        assertEquals(TouchAction.Down, frames.onEvent(6, Kind.Down, 61f, 1190f, 0u)?.action)
    }

    @Test
    fun blackBarsAreOutsideThePicture() {
        // A 4:3 screen showing a 16:10 picture: bars above and below.
        val square = TouchFrames(cornerPx = 60f).apply { layout(1600f, 1200f, 1.6f) }
        // The picture is 1600 × 1000, from y = 100.
        assertEquals(0, square.onEvent(1, Kind.Down, 800f, 50f, 0u)?.y)
        assertEquals(32767, square.onEvent(1, Kind.Move, 800f, 600f, 0u)?.y)
        assertEquals(65535, square.onEvent(1, Kind.Move, 800f, 1150f, 0u)?.y)
    }
}
