package io.github.hugoambiehl.padboard.ui.grid

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.hugoambiehl.padboard.protocol.ButtonView
import io.github.hugoambiehl.padboard.protocol.Category
import io.github.hugoambiehl.padboard.ui.theme.PadboardTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * A button held on the tablet, then swiped to the next page before the
 * finger lifts: the PC must get `button:release` as soon as the pager takes
 * the gesture over, not at the lift (Windows test plan 38.4: ETS2's air
 * horn kept sounding through the page swipe). Run on an emulator with
 * `scripts/tablet-ui-tests.sh`.
 */
@RunWith(AndroidJUnit4::class)
class ButtonTileSwipeTest {
    @get:Rule
    val rule = createComposeRule()

    private val button = ButtonView(
        id = "horn",
        row = 0u,
        col = 0u,
        label = "Klaxon",
        category = Category.Pink,
        active = false,
        unavailable = false
    )

    @Test
    fun aHeldButtonIsReleasedWhenThePagerTakesTheSwipeOver() {
        val events = mutableListOf<String>()
        rule.setContent {
            PadboardTheme {
                val pager = rememberPagerState { 2 }
                HorizontalPager(pager, Modifier.fillMaxSize().testTag("pager")) { page ->
                    Box(Modifier.fillMaxSize()) {
                        if (page == 0) {
                            ButtonTile(
                                button,
                                onPress = { events += "press" },
                                onRelease = { events += "release" },
                                modifier = Modifier.size(300.dp).testTag("tile")
                            )
                        }
                    }
                }
            }
        }

        // Held still past the hold delay: pressed, not released.
        rule.onNodeWithTag("tile").performTouchInput { down(center) }
        rule.mainClock.advanceTimeBy(500)
        rule.waitForIdle()
        assertEquals(listOf("press"), events)

        // The finger swipes left: the pager takes over, the PC is told now.
        rule.onNodeWithTag("pager").performTouchInput {
            repeat(12) { moveBy(Offset(-40f, 0f)) }
        }
        rule.waitForIdle()
        assertEquals("released before the finger lifts", listOf("press", "release"), events)

        // The lift sends nothing more.
        rule.onNodeWithTag("pager").performTouchInput { up() }
        rule.waitForIdle()
        assertEquals(listOf("press", "release"), events)
    }

    @Test
    fun aHeldButtonStaysDownWhileTheFingerStaysOnIt() {
        val events = mutableListOf<String>()
        rule.setContent {
            PadboardTheme {
                val pager = rememberPagerState { 2 }
                HorizontalPager(pager, Modifier.fillMaxSize().testTag("pager")) { page ->
                    Box(Modifier.fillMaxSize()) {
                        if (page == 0) {
                            ButtonTile(
                                button,
                                onPress = { events += "press" },
                                onRelease = { events += "release" },
                                modifier = Modifier.size(300.dp).testTag("tile")
                            )
                        }
                    }
                }
            }
        }

        rule.onNodeWithTag("tile").performTouchInput { down(center) }
        rule.mainClock.advanceTimeBy(500)
        rule.onNodeWithTag("tile").performTouchInput { moveBy(Offset(2f, 1f)) }
        rule.mainClock.advanceTimeBy(1500)
        rule.waitForIdle()
        assertEquals(listOf("press"), events)
        rule.onNodeWithTag("tile").performTouchInput { up() }
        rule.waitForIdle()
        assertEquals(listOf("press", "release"), events)
    }
}
