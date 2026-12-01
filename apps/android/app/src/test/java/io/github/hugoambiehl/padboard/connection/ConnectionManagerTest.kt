package io.github.hugoambiehl.padboard.connection

import io.github.hugoambiehl.padboard.protocol.AuthStatus
import io.github.hugoambiehl.padboard.protocol.ButtonView
import io.github.hugoambiehl.padboard.protocol.Category
import io.github.hugoambiehl.padboard.protocol.ErrorCode
import io.github.hugoambiehl.padboard.protocol.ErrorPayload
import io.github.hugoambiehl.padboard.protocol.ErrorReason
import io.github.hugoambiehl.padboard.protocol.Fingerprint
import io.github.hugoambiehl.padboard.protocol.GridSize
import io.github.hugoambiehl.padboard.protocol.KioskExitOrigin
import io.github.hugoambiehl.padboard.protocol.KioskLeft
import io.github.hugoambiehl.padboard.protocol.Layout
import io.github.hugoambiehl.padboard.protocol.Message
import io.github.hugoambiehl.padboard.protocol.NavigatePayload
import io.github.hugoambiehl.padboard.protocol.NavigateTarget
import io.github.hugoambiehl.padboard.protocol.PROTOCOL_VERSION
import io.github.hugoambiehl.padboard.protocol.Page
import io.github.hugoambiehl.padboard.protocol.PairFailurePayload
import io.github.hugoambiehl.padboard.protocol.PairFailureReason
import io.github.hugoambiehl.padboard.protocol.PairSuccessPayload
import io.github.hugoambiehl.padboard.protocol.ProfileInfo
import io.github.hugoambiehl.padboard.protocol.ScreenCapability
import io.github.hugoambiehl.padboard.protocol.ScreenDecoder
import io.github.hugoambiehl.padboard.protocol.ScreenOfferPayload
import io.github.hugoambiehl.padboard.protocol.ScreenStopPayload
import io.github.hugoambiehl.padboard.protocol.ScreenStopReason
import io.github.hugoambiehl.padboard.protocol.ScreenStoppedPayload
import io.github.hugoambiehl.padboard.protocol.ScreenStoppedReason
import io.github.hugoambiehl.padboard.protocol.SessionMode
import io.github.hugoambiehl.padboard.protocol.TabletStatusPayload
import io.github.hugoambiehl.padboard.protocol.UPDATE_CHUNK_SIZE
import io.github.hugoambiehl.padboard.protocol.UpdateOfferPayload
import io.github.hugoambiehl.padboard.protocol.UpdateOutcome
import io.github.hugoambiehl.padboard.protocol.VideoCodec
import io.github.hugoambiehl.padboard.protocol.WelcomePayload
import io.github.hugoambiehl.padboard.protocol.parseMessage
import io.github.hugoambiehl.padboard.protocol.toJson
import java.io.File
import java.nio.file.Files
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import okio.ByteString.Companion.toByteString
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The connection manager against a fake PC that has both transports: a plain
 * USB port and a TLS Wi-Fi port with its own key, like the desktop app.
 */
class ConnectionManagerTest {
    private val pc = FakePc("pc-1", "PC-TEST")
    private val other = FakePc("pc-2", "OTHER-PC")
    private val scope = CoroutineScope(SupervisorJob())
    private val pairing = MemoryPairing()
    private val directory = FakeDirectory()

    private val config =
        ConnectionManager.Config(
            usbEndpoint = Endpoint("127.0.0.1", pc.usb.port),
            handshakeTimeout = 2.seconds,
            usbProbeEvery = 150.milliseconds,
            pingEvery = 200.milliseconds,
            deadAfter = 1.seconds,
            retryMin = 50.milliseconds,
            retryMax = 200.milliseconds,
            supersededPause = 500.milliseconds,
            supersededPauseMax = 2.seconds,
            updatePiecePause = 20.milliseconds
        )
    private val manager = ConnectionManager(scope, OkHttpClient(), pairing, directory, "Test tablet", config)
    private val updateDir: File = Files.createTempDirectory("padboard-update").toFile()
    private val updater = FakeUpdater(updateDir)

    /** A manager that installs updates (kiosk mode unless told otherwise). */
    private val updating by lazy {
        ConnectionManager(scope, OkHttpClient(), pairing, directory, "Test tablet", config, updater)
    }

    @After
    fun tearDown() {
        scope.cancel()
        pc.close()
        other.close()
        updateDir.deleteRecursively()
    }

    private fun <T> await(flow: StateFlow<T>, what: String, predicate: (T) -> Boolean): T = runBlocking {
        try {
            withTimeout(8.seconds) { flow.first(predicate) }
        } catch (e: kotlinx.coroutines.TimeoutCancellationException) {
            throw AssertionError("timed out waiting for $what (last: ${flow.value})", e)
        }
    }

    private fun connected(transport: Transport) = await(manager.state, "connected over $transport") {
        it is LinkState.Connected && it.transport == transport
    } as LinkState.Connected

    private fun paired(withPc: FakePc = pc) {
        val token = "token-of-tablet"
        withPc.tokens[DEVICE_ID] = token
        runBlocking {
            pairing.save(
                PairedPc(
                    serverId = withPc.serverId,
                    serverName = withPc.name,
                    token = token,
                    spkiSha256 = Base64.getEncoder().encodeToString(Fingerprint.spkiSha256(withPc.spki)),
                    lastEndpoint = withPc.wifiEndpoint
                )
            )
        }
    }

    @Test
    fun usbIsUsedFirstWithoutPairingAndWithoutToken() {
        pc.usbAvailable = true
        paired()
        manager.start(DEVICE_ID)
        val state = connected(Transport.Usb)
        assertEquals("PC-TEST", state.serverName)
        assertTrue(state.paired)
        assertNotNull(await(manager.layout, "layout") { it != null })
        // The token never travels over plain USB.
        assertTrue(pc.hellos.all { it.second == null || it.first == Transport.Wifi })
    }

    @Test
    fun aUsbRefusalIsShownUntilUsbWorksAgain() {
        pc.usbAvailable = true
        pc.usbUnverified = true
        manager.start(DEVICE_ID)
        await(manager.usbRefused, "USB refused") { it }
        await(manager.state, "setup screen") { it == LinkState.Unpaired }
        pc.usbUnverified = false
        connected(Transport.Usb)
        assertFalse(manager.usbRefused.value)
    }

    @Test
    fun aSecondScreenIsAnnouncedOfferedOpenedAndLeft() {
        val capability =
            ScreenCapability(1920u, 1200u, listOf(ScreenDecoder(VideoCodec.H264, 1920u, 1088u)), touch = false)
        val m =
            ConnectionManager(
                scope,
                OkHttpClient(),
                pairing,
                directory,
                "Test tablet",
                config,
                screenCapability = { capability }
            )
        pc.usbAvailable = true
        m.start(DEVICE_ID)
        await(m.state, "connected") { it is LinkState.Connected }
        assertEquals(capability, pc.helloPayloads.last().screen)

        val payload = ScreenOfferPayload("ticket-secret", VideoCodec.H264, 1728u, 1080u, 60u)
        pc.sendToTablets(Message.ScreenOffer(payload))
        val offer = await(m.screen, "offer") { it != null }!!
        assertEquals(payload, offer.payload)
        assertFalse("the ticket is never printed", offer.toString().contains("ticket-secret"))

        // The stream goes to the session's transport, the ticket in a header.
        val socket = offer.open(object : WebSocketListener() {})
        runBlocking { withTimeout(5.seconds) { while (pc.streamRequests.isEmpty()) delay(20) } }
        assertEquals("/stream" to "ticket-secret", pc.streamRequests.single())
        socket.cancel()

        m.stopScreen(offer, ScreenStopReason.User)
        await(m.screen, "left") { it == null }
        await(pc.receivedFlow, "screen:stop") { messages ->
            messages.any { it == Message.ScreenStop(ScreenStopPayload(ScreenStopReason.User)) }
        }

        // The PC stops the next one; a lost session ends its offer too.
        pc.sendToTablets(Message.ScreenOffer(payload))
        await(m.screen, "second offer") { it != null }
        pc.sendToTablets(Message.ScreenStopped(ScreenStoppedPayload(ScreenStoppedReason.Stopped)))
        await(m.screen, "stopped by the PC") { it == null }
        pc.sendToTablets(Message.ScreenOffer(payload))
        await(m.screen, "third offer") { it != null }
        pc.dropUsb()
        await(m.screen, "session lost") { it == null }
    }

    @Test
    fun buttonUpdatesAndNavigationReachTheUi() {
        pc.usbAvailable = true
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        await(manager.layout, "layout") { it != null }
        val navigation = CoroutineScope(SupervisorJob()).async {
            withTimeout(5.seconds) { manager.navigations.first() }
        }
        // The collector must be subscribed before the PC sends.
        Thread.sleep(100)

        pc.sendToTablets(Message.ButtonUpdate(button("copy", "Copié").copy(active = true, badge = "OK")))
        val updated = await(manager.layout, "updated button") { it?.pages?.first()?.buttons?.first()?.active == true }
        assertEquals("Copié", updated!!.pages.first().buttons.first().label)
        assertEquals("OK", updated.pages.first().buttons.first().badge)

        pc.sendToTablets(Message.Navigate(NavigatePayload(NavigateTarget.Next)))
        assertEquals(NavigateTarget.Next, runBlocking { navigation.await() }.to)
    }

    @Test
    fun aFailedPressReachesTheUiWithItsReason() {
        pc.usbAvailable = true
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        await(manager.layout, "layout") { it != null }
        val failures = CoroutineScope(SupervisorJob()).async {
            withTimeout(5.seconds) { manager.actionFailures.take(2).toList() }
        }
        // The collector must be subscribed before the PC sends.
        Thread.sleep(100)

        pc.sendToTablets(Message.Error(ErrorPayload(ErrorCode.ActionFailed, "boom")))
        pc.sendToTablets(Message.Error(ErrorPayload(ErrorCode.ActionFailed, "refused", ErrorReason.ScreenRefused)))
        assertEquals(listOf(null, ErrorReason.ScreenRefused), runBlocking { failures.await() })
        assertTrue(manager.state.value is LinkState.Connected)
    }

    @Test
    fun withoutUsbThePairedPcIsReachedOverWifi() {
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Wifi)
        manager.press("copy")
        await(pc.pressesFlow, "press") { "copy" in it }
    }

    @Test
    fun unpairedWithoutUsbShowsSetup() {
        manager.start(DEVICE_ID)
        await(manager.state, "unpaired") { it == LinkState.Unpaired }
    }

    @Test
    fun pluggingUsbSwitchesBeforeWifiCloses() {
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Wifi)
        pc.usbAvailable = true
        connected(Transport.Usb)
        // The PC saw the Wi-Fi session superseded by USB: no gap.
        assertTrue(pc.superseded.get() >= 1)
        manager.press("terminal")
        await(pc.pressesFlow, "press over USB") { "terminal" in it }
    }

    /**
     * Two copies of this tablet's connection (two activities of the app, seen
     * on Android 12L in kiosk mode) took the PC from each other every
     * `retryMin`: thousands of sessions an hour. A session replaced by
     * another one of this tablet now waits longer and longer before taking
     * the PC back.
     */
    @Test
    fun aTabletSupersededAgainAndAgainBacksOff() {
        pc.usbAvailable = true
        val twinScope = CoroutineScope(SupervisorJob())
        try {
            val twin =
                ConnectionManager(twinScope, OkHttpClient(), MemoryPairing(), FakeDirectory(), "Test tablet", config)
            manager.start(DEVICE_ID)
            connected(Transport.Usb)
            twin.start(DEVICE_ID)
            Thread.sleep(3_000)
            // Without the back-off: one supersede every retryMin + handshake (dozens).
            assertTrue("superseded ${pc.superseded.get()} times in 3 s", pc.superseded.get() <= 8)
        } finally {
            twinScope.cancel()
        }
    }

    /** Replaced once (the other copy went away): the PC is taken back after the pause. */
    @Test
    fun aTabletSupersededOnceComesBack() {
        pc.usbAvailable = true
        val twinScope = CoroutineScope(SupervisorJob())
        val twin = ConnectionManager(twinScope, OkHttpClient(), MemoryPairing(), FakeDirectory(), "Test tablet", config)
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        twin.start(DEVICE_ID)
        val deadline = System.currentTimeMillis() + 5_000
        while (pc.superseded.get() == 0) {
            assertTrue("never superseded", System.currentTimeMillis() < deadline)
            Thread.sleep(20)
        }
        twinScope.cancel()
        // The press can only come from this manager, once it has the PC again.
        runBlocking {
            withTimeout(8.seconds) {
                while ("copy" !in pc.pressesFlow.value) {
                    manager.press("copy")
                    kotlinx.coroutines.delay(100)
                }
            }
        }
    }

    /**
     * Android 17 without the local network permission (#31): Wi-Fi is not
     * tried and the tablet says why; USB (loopback) still works.
     */
    @Test
    fun withoutLocalNetworkAccessOnlyUsbIsUsed() {
        paired()
        val blocked =
            ConnectionManager(scope, OkHttpClient(), pairing, directory, "Test tablet", config, localNetwork = {
                false
            })
        blocked.start(DEVICE_ID)
        val searching = await(blocked.state, "searching") { it is LinkState.Searching } as LinkState.Searching
        assertFalse("the tablet says the local network is off", searching.localNetwork)
        Thread.sleep(500)
        assertTrue("no Wi-Fi attempt", pc.hellos.none { it.first == Transport.Wifi })
        pc.usbAvailable = true
        await(blocked.state, "connected over USB") { it is LinkState.Connected && it.transport == Transport.Usb }
    }

    @Test
    fun unpluggingUsbWithoutPairingKeepsLookingForThatPc() {
        pc.usbAvailable = true
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        // Connected comes before the layout: wait for it, or "the grid stays"
        // below checks a grid that never arrived.
        await(manager.layout, "layout") { it != null }
        pc.usbAvailable = false
        pc.dropUsb()
        val searching = await(manager.state, "searching over USB") { it is LinkState.Searching } as LinkState.Searching
        assertEquals(pc.name, searching.serverName)
        assertFalse("not paired: only the cable can bring it back", searching.wifi)
        assertNotNull("the grid stays", manager.layout.value)
        pc.usbAvailable = true
        connected(Transport.Usb)
    }

    @Test
    fun unpluggingUsbFromAnotherPcNamesThatPc() {
        // Paired over Wi-Fi with another PC (switched off), plugged into this one.
        paired(other)
        other.close()
        pc.usbAvailable = true
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        pc.usbAvailable = false
        pc.dropUsb()
        val searching = await(manager.state, "searching") { it is LinkState.Searching } as LinkState.Searching
        assertEquals("the PC on the cable, not the paired one", pc.name, searching.serverName)
        assertFalse(searching.wifi)
    }

    @Test
    fun unpluggingUsbFallsBackToWifi() {
        pc.usbAvailable = true
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Usb)
        pc.usbAvailable = false
        pc.dropUsb()
        connected(Transport.Wifi)
    }

    @Test
    fun addressesAreTriedInOrderUntilTheRightPcAnswers() {
        paired()
        runBlocking { pairing.save(pairing.load()!!.copy(lastEndpoint = null)) }
        // mDNS lists another PC's address first: wrong serverId and key, skipped.
        directory.pcs.value =
            listOf(DiscoveredPc(pc.serverId, pc.name, 2, listOf("127.0.0.1"), other.wifi.port)) +
            listOf(DiscoveredPc(pc.serverId, pc.name, 2, listOf("127.0.0.1"), pc.wifi.port))
        manager.start(DEVICE_ID)
        connected(Transport.Wifi)
        assertEquals(pc.wifiEndpoint, runBlocking { pairing.load()?.lastEndpoint })
        assertTrue("the other PC must never see the token", other.hellos.none { it.second != null })
    }

    @Test
    fun aPcWithAnotherKeyIsRefused() {
        paired()
        // Same serverId, but a different key: a PC impersonating the paired one.
        runBlocking { pairing.save(pairing.load()!!.copy(lastEndpoint = other.wifiEndpoint)) }
        manager.start(DEVICE_ID)
        await(manager.state, "searching") { it is LinkState.Searching }
        assertTrue("TLS must fail before hello", other.hellos.isEmpty())
    }

    @Test
    fun revocationForgetsThePairing() {
        paired()
        manager.start(DEVICE_ID)
        connected(Transport.Wifi)
        pc.revokeAll()
        await(manager.state, "unpaired") { it == LinkState.Unpaired }
        assertNull(runBlocking { pairing.load() })
    }

    @Test
    fun pairingStoresTokenKeyAndServer() {
        pc.pin = "123456"
        manager.start(DEVICE_ID)
        await(manager.state, "unpaired") { it == LinkState.Unpaired }
        manager.pair(DiscoveredPc(pc.serverId, pc.name, 2, listOf("127.0.0.1"), pc.wifi.port))
        val pinScreen = await(manager.state, "PIN screen") { it is LinkState.Pairing } as LinkState.Pairing
        assertEquals(Fingerprint.short(pc.spki), pinScreen.fingerprint)

        manager.submitPin("000000")
        val refused = await(manager.state, "refused") {
            it is LinkState.Pairing && it.failure != null
        } as LinkState.Pairing
        assertEquals(PairFailureReason.InvalidPin, refused.failure)
        assertEquals(4, refused.attemptsLeft)

        manager.submitPin("123456")
        assertTrue(connected(Transport.Wifi).paired)
        val stored = runBlocking { pairing.load() }!!
        assertEquals(pc.serverId, stored.serverId)
        assertEquals(pc.tokens[DEVICE_ID], stored.token)
        assertTrue(Fingerprint.spkiSha256(pc.spki).contentEquals(stored.pin))
    }

    @Test
    fun aDeadLinkIsDetectedByTheHeartbeat() {
        paired()
        manager.start(DEVICE_ID)
        val first = connected(Transport.Wifi)
        assertFalse(first.latencyMs != null && first.latencyMs!! < 0)
        await(manager.state, "latency") { it is LinkState.Connected && it.latencyMs != null }
        pc.mute = true // stops answering, socket stays open
        await(manager.state, "lost") { it !is LinkState.Connected }
    }

    @Test
    fun aPcAnnouncedButUnreachableIsSaidSo() {
        paired()
        // Announced by mDNS at an address that does not answer (the network
        // keeps them apart), and the PC's own address is down too.
        pc.close()
        directory.pcs.value = listOf(DiscoveredPc(pc.serverId, pc.name, 5, listOf("127.0.0.1"), 9))
        manager.start(DEVICE_ID)
        val state = await(manager.state, "searching") { it is LinkState.Searching } as LinkState.Searching
        assertTrue(state.announced)
    }

    // ─── Protocol 5: versions and updates ────────────────────────────────

    private fun connectedOverUsb(m: ConnectionManager) {
        pc.usbAvailable = true
        m.start(DEVICE_ID)
        await(m.state, "connected") { it is LinkState.Connected || it is LinkState.UpdateOnly }
    }

    private fun sha256(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") {
        "%02x".format(it)
    }

    private fun apk(size: Int) = ByteArray(size) { (it % 251).toByte() }

    private fun offer(bytes: ByteArray, code: UInt = 30099u, sha: String = sha256(bytes)) =
        Message.UpdateOffer(UpdateOfferPayload("0.3.0", code, bytes.size.toUInt(), sha))

    @Test
    fun helloCarriesTheAppVersionAndKioskMode() {
        connectedOverUsb(updating)
        val hello = pc.helloPayloads.last()
        assertEquals("0.2.0", hello.appVersion)
        assertEquals(20099u, hello.appVersionCode)
        assertEquals(true, hello.silentInstall)
    }

    @Test
    fun aKioskExitIsReportedToThePcOnce() {
        // Left with the hidden gesture while away from the PC: told at the next connection.
        val exits =
            object : KioskExitLog {
                var left: KioskLeft? = KioskLeft(KioskExitOrigin.Gesture, 42u)
                var reports = 0

                override fun pending() = left

                override fun reported() {
                    reports++
                    left = null
                }
            }
        val m = ConnectionManager(scope, OkHttpClient(), pairing, directory, "Test tablet", config, kioskExits = exits)
        connectedOverUsb(m)
        fun statuses() = pc.received.filterIsInstance<Message.TabletStatus>().map { it.payload }
        runBlocking { withTimeout(5.seconds) { pc.receivedFlow.first { _ -> statuses().isNotEmpty() } } }
        assertEquals(TabletStatusPayload(false, KioskLeft(KioskExitOrigin.Gesture, 42u)), statuses().single())
        // The next status no longer carries it.
        m.setKiosk(true)
        runBlocking { withTimeout(5.seconds) { pc.receivedFlow.first { _ -> statuses().size == 2 } } }
        assertEquals(TabletStatusPayload(true, null), statuses().last())
        assertEquals(1, exits.reports)
    }

    @Test
    fun anotherProtocolOnlyServesUpdates() {
        pc.protocol = PROTOCOL_VERSION + 1u
        connectedOverUsb(updating)
        val state = await(updating.state, "update only") { it is LinkState.UpdateOnly } as LinkState.UpdateOnly
        assertTrue("the PC is newer: the tablet is the one to update", state.pcIsNewer)
        updating.press("copy")
        // Pings go on (frozen core); nothing else is sent: no kiosk status, no press.
        runBlocking { withTimeout(5.seconds) { pc.receivedFlow.first { list -> list.any { it is Message.Ping } } } }
        assertTrue(pc.received.none { it is Message.TabletStatus || it is Message.ButtonPress })
        assertNull(updating.layout.value)
    }

    @Test
    fun anOlderPcIsTheOneToUpdate() {
        pc.protocol = PROTOCOL_VERSION - 1u
        connectedOverUsb(updating)
        val state = await(updating.state, "update only") { it is LinkState.UpdateOnly } as LinkState.UpdateOnly
        assertFalse(state.pcIsNewer)
    }

    @Test
    fun anUpdateIsReceivedCheckedAndInstalledInKioskMode() {
        // Three pieces, the last one short.
        val bytes = apk(2 * UPDATE_CHUNK_SIZE.toInt() + 1234)
        pc.apk = bytes
        connectedOverUsb(updating)
        pc.sendToTablets(offer(bytes))
        val installed = await(updater.installed, "installed") { it != null }
        assertTrue(bytes.contentEquals(installed))
        runBlocking { withTimeout(5.seconds) { pc.results.first { UpdateOutcome.Installing in it } } }
        assertEquals(UpdateProgress.Installing("0.3.0"), updating.update.value)
        assertEquals(3, pc.received.count { it is Message.UpdateRequest })
        // Paced: each piece but the first waits for the pause.
        val times = pc.requestTimes.toList()
        assertTrue("pieces too close: $times", times.zipWithNext { a, b -> b - a }.all { it >= 15 })
    }

    @Test
    fun updatesAreRefusedOutsideKioskModeAndWhenNotNewer() {
        val bytes = apk(1000)
        pc.apk = bytes
        updater.silent = false
        connectedOverUsb(updating)
        pc.sendToTablets(offer(bytes))
        runBlocking { withTimeout(5.seconds) { pc.results.first { UpdateOutcome.NotDeviceOwner in it } } }
        updater.silent = true
        pc.sendToTablets(offer(bytes, code = 20099u))
        runBlocking { withTimeout(5.seconds) { pc.results.first { UpdateOutcome.NotNewer in it } } }
        assertTrue(pc.received.none { it is Message.UpdateRequest })
        assertNull(updater.installed.value)
    }

    @Test
    fun aDamagedOrRefusedApkIsNeitherInstalledNorKept() {
        val bytes = apk(5000)
        pc.apk = bytes
        connectedOverUsb(updating)
        pc.sendToTablets(offer(bytes, sha = sha256(byteArrayOf(1))))
        runBlocking { withTimeout(5.seconds) { pc.results.first { UpdateOutcome.BadHash in it } } }
        assertEquals(UpdateProgress.Failed("0.3.0", UpdateOutcome.BadHash), updating.update.value)
        updater.refuse = UpdateOutcome.BadCertificate
        pc.sendToTablets(offer(bytes))
        runBlocking { withTimeout(5.seconds) { pc.results.first { UpdateOutcome.BadCertificate in it } } }
        assertNull(updater.installed.value)
        assertTrue("received files are deleted", updateDir.listFiles().orEmpty().isEmpty())
        updating.dismissUpdate()
        await(updating.update, "dismissed") { it == null }
    }

    @Test
    fun aTransferCutMidwayKeepsNothingSaysSoAndCanStartAgain() {
        val bytes = apk(3 * UPDATE_CHUNK_SIZE.toInt())
        pc.apk = bytes
        pc.cutAfterPieces = 1
        connectedOverUsb(updating)
        pc.sendToTablets(offer(bytes))
        await(updating.update, "interrupted") { it is UpdateProgress.Failed }
        assertEquals(UpdateProgress.Failed("0.3.0", UpdateOutcome.TransferFailed), updating.update.value)
        assertNull("nothing installed", updater.installed.value)
        assertTrue("the partial file is deleted", updateDir.listFiles().orEmpty().isEmpty())
        // Reconnected, the same update goes through.
        pc.cutAfterPieces = Int.MAX_VALUE
        await(updating.state, "reconnected") { it is LinkState.Connected }
        Thread.sleep(300)
        pc.sendToTablets(offer(bytes))
        val installed = await(updater.installed, "installed after reconnecting") { it != null }
        assertTrue(bytes.contentEquals(installed))
    }

    private companion object {
        const val DEVICE_ID = "tablet-1"
    }
}

/** Installs nothing: records what it would install. */
private class FakeUpdater(private val dir: File) : AppUpdater {
    @Volatile var silent = true

    @Volatile var refuse: UpdateOutcome? = null
    val installed = MutableStateFlow<ByteArray?>(null)
    override val versionName = "0.2.0"
    override val versionCode: Long = 20099

    override fun canInstallSilently() = silent

    override fun newApkFile(): File = File.createTempFile("update", ".apk", dir)

    override fun check(apk: File, offer: UpdateOfferPayload): UpdateOutcome? = refuse

    override fun install(apk: File) {
        installed.value = apk.readBytes()
        apk.delete()
    }

    override val failures = MutableSharedFlow<UpdateOutcome>()
}

// ─── Fakes ──────────────────────────────────────────────────────────────

private class MemoryPairing : PairingRepository {
    @Volatile private var pc: PairedPc? = null

    override suspend fun load() = pc

    override suspend fun save(pc: PairedPc) {
        this.pc = pc
    }

    override suspend fun clear() {
        pc = null
    }

    override suspend fun updateEndpoint(endpoint: Endpoint) {
        pc = pc?.copy(lastEndpoint = endpoint)
    }
}

private class FakeDirectory : PcDirectory {
    override val pcs = MutableStateFlow<List<DiscoveredPc>>(emptyList())
}

/** A desktop app: USB port (plain) and Wi-Fi port (TLS, own key). */
private class FakePc(val serverId: String, val name: String) {
    private val certificate = HeldCertificate.Builder().build()
    val spki: ByteArray = certificate.certificate.publicKey.encoded
    val tokens = ConcurrentHashMap<String, String>()
    val hellos = CopyOnWriteArrayList<Pair<Transport, String?>>()
    val helloPayloads = CopyOnWriteArrayList<io.github.hugoambiehl.padboard.protocol.HelloPayload>()
    val received = CopyOnWriteArrayList<Message>()
    val receivedFlow = MutableStateFlow<List<Message>>(emptyList())
    val results = MutableStateFlow<List<UpdateOutcome>>(emptyList())

    /** The protocol this PC speaks: another one gives update-only sessions. */
    @Volatile var protocol: UInt = PROTOCOL_VERSION

    /** The APK served to `update:request`. */
    @Volatile var apk: ByteArray? = null

    /** When each `update:request` arrived (ms). */
    val requestTimes = CopyOnWriteArrayList<Long>()

    /** After this many pieces, the connection is cut (a link lost mid-transfer). */
    @Volatile var cutAfterPieces: Int = Int.MAX_VALUE
    private val piecesServed = AtomicInteger()
    val pressesFlow = MutableStateFlow<List<String>>(emptyList())
    val superseded = AtomicInteger()

    @Volatile var usbAvailable = false

    /** Stream connections opened: path and ticket header. */
    val streamRequests = CopyOnWriteArrayList<Pair<String?, String?>>()

    /** The PC cannot check that USB connections come from adb (usb_peer). */
    @Volatile var usbUnverified = false

    @Volatile var pin: String? = null

    @Volatile var mute = false

    private val sessions = ConcurrentHashMap<String, WebSocket>()
    private val usbSockets = CopyOnWriteArrayList<WebSocket>()

    val usb = MockWebServer().apply { dispatcher = dispatcherFor(Transport.Usb) }
    val wifi =
        MockWebServer().apply {
            dispatcher = dispatcherFor(Transport.Wifi)
            useHttps(HandshakeCertificates.Builder().heldCertificate(certificate).build().sslSocketFactory())
        }

    init {
        usb.start()
        wifi.start()
    }

    val wifiEndpoint get() = Endpoint("127.0.0.1", wifi.port)

    fun close() {
        usb.close()
        wifi.close()
    }

    /** Cable unplugged: the forwarded connections end. */
    fun dropUsb() = usbSockets.forEach { it.close(1001, "unplugged") }

    /** Sends to every authenticated session (state changes, navigation). */
    fun sendToTablets(message: Message) = sessions.values.forEach { send(it, message) }

    fun revokeAll() {
        tokens.clear()
        sessions.values.forEach { send(it, Message.Error(ErrorPayload(ErrorCode.Revoked, "revoked"))) }
    }

    private fun dispatcherFor(transport: Transport) = object : Dispatcher() {
        override fun dispatch(request: RecordedRequest): MockResponse = if (request.url.encodedPath == "/stream") {
            streamRequests += request.url.encodedPath to request.headers["x-padboard-ticket"]
            MockResponse.Builder().webSocketUpgrade(object : WebSocketListener() {}).build()
        } else if (transport == Transport.Usb &&
            !usbAvailable
        ) {
            MockResponse.Builder().code(503).build()
        } else {
            MockResponse.Builder().webSocketUpgrade(Listener(transport)).build()
        }
    }

    private fun send(ws: WebSocket, message: Message) = ws.send(message.toJson())

    private val layout =
        Layout(
            ProfileInfo("demo", "Démo"),
            GridSize(5u, 3u),
            listOf(Page("p1", listOf(button("copy", "Copier")))),
            folders = emptyList()
        )

    private inner class Listener(private val transport: Transport) : WebSocketListener() {
        private var deviceId: String? = null
        private var authenticated = false

        override fun onOpen(webSocket: WebSocket, response: Response) {
            if (transport == Transport.Usb) usbSockets += webSocket
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            if (mute) return
            val parsed = parseMessage(text)
            received += parsed
            receivedFlow.value = received.toList()
            when (val message = parsed) {
                is Message.UpdateRequest -> {
                    requestTimes += System.currentTimeMillis()
                    val bytes = apk ?: return
                    if (piecesServed.incrementAndGet() > cutAfterPieces) {
                        webSocket.cancel()
                        return
                    }
                    val offset = message.payload.offset.toInt()
                    val end = minOf(bytes.size, offset + UPDATE_CHUNK_SIZE.toInt())
                    val frame = byteArrayOf(
                        (offset ushr 24).toByte(),
                        (offset ushr 16).toByte(),
                        (offset ushr 8).toByte(),
                        offset.toByte()
                    ) + bytes.copyOfRange(offset, end)
                    webSocket.send(frame.toByteString())
                }
                is Message.UpdateResult -> results.value = results.value + message.payload.outcome
                is Message.Hello -> {
                    if (transport == Transport.Usb && usbUnverified) {
                        val error = ErrorPayload(ErrorCode.Unauthorized, "unverified", ErrorReason.UsbUnverified)
                        send(webSocket, Message.Error(error))
                        webSocket.close(1000, null)
                        return
                    }
                    val hello = message.payload
                    deviceId = hello.deviceId
                    hellos += transport to hello.token
                    helloPayloads += hello
                    val auth =
                        when {
                            transport == Transport.Usb -> AuthStatus.Authenticated
                            hello.token == null -> AuthStatus.PairingRequired
                            tokens[hello.deviceId] == hello.token -> AuthStatus.Authenticated
                            else -> AuthStatus.TokenRejected
                        }
                    val mode = if (protocol == PROTOCOL_VERSION) SessionMode.Full else SessionMode.UpdateOnly
                    val welcome = Message.Welcome(WelcomePayload(protocol, name, serverId, auth, mode))
                    if (auth == AuthStatus.Authenticated) {
                        authenticate(webSocket) { send(webSocket, welcome) }
                    } else {
                        send(webSocket, welcome)
                    }
                }
                is Message.PairRequest -> {
                    if (message.payload.pin == pin) {
                        val token = "token-${System.nanoTime()}"
                        tokens[deviceId!!] = token
                        authenticate(webSocket) { send(webSocket, Message.PairSuccess(PairSuccessPayload(token))) }
                    } else {
                        send(webSocket, Message.PairFailure(PairFailurePayload(PairFailureReason.InvalidPin, 4u)))
                    }
                }
                is Message.Ping -> if (authenticated) send(webSocket, Message.Pong(message.payload))
                is Message.ButtonPress -> pressesFlow.value = pressesFlow.value + message.payload.buttonId
                else -> Unit
            }
        }

        /**
         * The session is registered before [announce] tells the tablet it is
         * authenticated: a test acting as soon as the tablet is connected
         * (revocation…) must find it.
         */
        private fun authenticate(webSocket: WebSocket, announce: () -> Unit) {
            authenticated = true
            sessions.put(deviceId!!, webSocket)?.let { previous ->
                superseded.incrementAndGet()
                send(previous, Message.Error(ErrorPayload(ErrorCode.Superseded, "superseded")))
                previous.close(1000, null)
            }
            announce()
            if (protocol == PROTOCOL_VERSION) send(webSocket, Message.LayoutSync(layout))
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
            sessions.remove(deviceId ?: return, webSocket)
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            sessions.remove(deviceId ?: return, webSocket)
        }
    }
}

private fun button(id: String, label: String) =
    ButtonView(id, 0u, 0u, label, category = Category.Blue, active = false, unavailable = false)
