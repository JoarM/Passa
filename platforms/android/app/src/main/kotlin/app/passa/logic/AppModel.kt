package app.passa.logic

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.passa.core.CoreConfig
import app.passa.core.Device
import app.passa.core.Direction
import app.passa.core.Event
import app.passa.core.EventListener
import app.passa.core.PassaCore
import app.passa.core.SecretStore
import app.passa.core.SendItem
import app.passa.core.StorageProvider
import java.lang.ref.WeakReference

/**
 * The whole app's state, fed by the core's events: the Kotlin counterpart of
 * PassaKit's AppModel and the Windows app's MainViewModel. Events arrive on
 * the core's event thread and are posted to the main thread before anything
 * changes (architecture.md §4.3), so use the model from the main thread only.
 *
 * @param storage the platform's storage (MediaStore on Android); null uses
 *   the core's built-in storage and `config.defaultReceiveFolder` (tests).
 * @param savedIn where received files go, as the user knows it ("Downloads ›
 *   Passa"), when the core has no receive folder to show.
 * @param post runs work on the main thread. Tests pass their own.
 */
class AppModel(
    config: CoreConfig,
    secrets: SecretStore,
    storage: StorageProvider?,
    private val savedIn: String?,
    private val post: (() -> Unit) -> Unit,
) : AutoCloseable {
    private val core: PassaCore
    private val transfersById = HashMap<String, TransferItem>()
    private val knownNames = HashMap<String, String>()

    /** Offers set aside while their sender's codes are compared ("Trust…"). */
    private val offersWaitingForTrust = HashMap<String, OfferPrompt>()
    private val resolvedOffers = HashSet<String>()

    var devices by mutableStateOf<List<DeviceItem>>(emptyList())
        private set

    /** Newest first. */
    var transfers by mutableStateOf<List<TransferItem>>(emptyList())
        private set
    var trustedDevices by mutableStateOf<List<TrustedItem>>(emptyList())
        private set

    var thisDeviceName by mutableStateOf("")
        private set
    var fingerprint by mutableStateOf("")
        private set
    var shortFingerprint by mutableStateOf("")
        private set
    var receiving by mutableStateOf(false)
        private set
    var receiveFolder by mutableStateOf<String?>(null)
        private set
    var pairingUri by mutableStateOf<String?>(null)
        private set
    var port by mutableStateOf<UShort?>(null)
        private set
    var lastError by mutableStateOf<String?>(null)

    /** Whether any transfer is running. */
    var hasActiveTransfers by mutableStateOf(false)
        private set

    /** Offers waiting for an answer, oldest first. */
    var offers by mutableStateOf<List<OfferPrompt>>(emptyList())
        private set
    var verification by mutableStateOf<VerificationPrompt?>(null)
        private set

    /** A transfer finished, however it ended (for notifications). */
    var onTransferEnded: ((TransferItem) -> Unit)? = null

    /** An offer arrived (for notifications when the app isn't in front). */
    var onOfferArrived: ((OfferPrompt) -> Unit)? = null

    /** An offer was answered or ended elsewhere: remove its notification. */
    var onOfferClosed: ((String) -> Unit)? = null

    /** A verification code to show (for a notification when another device asks). */
    var onVerificationStarted: ((VerificationPrompt) -> Unit)? = null

    /** The codes with this device were compared: stop showing them. */
    var onVerificationEnded: ((String) -> Unit)? = null

    /**
     * A transfer started, was answered or ended (for the foreground service,
     * which also reads progress while transfers run).
     */
    var onTransfersChanged: (() -> Unit)? = null

    /** Files started on their way to a device (for its share shortcut). */
    var onSent: ((DeviceItem) -> Unit)? = null

    /** A device was blocked (its share shortcut goes). */
    var onBlocked: ((String) -> Unit)? = null

    init {
        val listener = Listener(WeakReference(this), post)
        core = if (storage == null) {
            PassaCore(config, listener, secrets)
        } else {
            PassaCore.withStorage(config, listener, storage, secrets)
        }
        refreshThisDevice()
        for (device in core.devices()) {
            upsert(device)
        }
        refreshTrusted()
    }

    override fun close() {
        core.stop()
        core.close()
    }

    // What the screens show

    /** Verification first: it's usually what the person just asked for. */
    val currentPrompt: Prompt?
        get() = verification?.let { Prompt.Verification(it) } ?: offers.firstOrNull()?.let { Prompt.Offer(it) }

    fun deviceTransfers(deviceId: String): List<TransferItem> = transfers.filter { it.deviceId == deviceId }

    fun nameOf(deviceId: String): String =
        devices.firstOrNull { it.id == deviceId }?.name ?: knownNames[deviceId] ?: "the other device"

    /** The offer waiting for an answer, if it still is. */
    fun offer(transferId: String): OfferPrompt? = offers.firstOrNull { it.transferId == transferId }

    /** Transfers that keep Passa running: everything active except offers nobody has answered yet. */
    val runningTransfers: List<TransferItem>
        get() = transfers.filter { it.isActive && !it.waitingForAnswer }.reversed()

    fun isTrusted(deviceId: String): Boolean = trustedDevices.any { it.id == deviceId && !it.isBlocked }

    /** Where received files go, for the offer sheet: "Downloads › Passa". */
    val savedInText: String?
        get() = receiveFolder?.let(Format::lastComponent) ?: savedIn

    // Commands

    fun start() {
        core.start()
        refreshThisDevice()
    }

    fun stop() {
        core.stop()
    }

    /**
     * Sends files and folders; returns false (with [lastError] set) if it
     * couldn't start.
     *
     * @param what what the card calls them: "Notes.pdf", "3 items".
     */
    fun send(device: DeviceItem, items: List<SendItem>, what: String): Boolean {
        if (items.isEmpty()) {
            return false
        }
        return try {
            val id = core.send(device.id, items)
            add(TransferItem(id, Direction.SENDING, device.name, device.id, what, items, what))
            onSent?.invoke(device)
            true
        } catch (e: Exception) {
            lastError = Wording.message(e)
            false
        }
    }

    /** "Try again" on a finished card. */
    fun retry(item: TransferItem) {
        val device = item.deviceId?.let { id -> devices.firstOrNull { it.id == id } }
        if (device == null) {
            lastError = "${item.deviceName} isn't nearby right now."
            return
        }
        send(device, item.sentItems, item.sentWhat)
    }

    fun respond(offer: OfferPrompt, accept: Boolean) {
        respond(offer.transferId, accept)
    }

    /**
     * Accept or Decline, by transfer ID (from a notification). An accepted
     * transfer counts as running straight away, so the foreground service
     * starts while Android still lets it (the user just answered).
     */
    fun respond(transferId: String, accept: Boolean) {
        offers = offers.filter { it.transferId != transferId }
        if (attempt { core.respondToOffer(transferId, accept) } && accept) {
            transfersById[transferId]?.let { item ->
                item.waitingForAnswer = false
                onTransfersChanged?.invoke()
            }
        }
    }

    /** "Trust…" on an offer: compare codes first; the offer comes back afterwards. */
    fun trustFromOffer(offer: OfferPrompt) {
        offers = offers.filter { it.transferId != offer.transferId }
        offersWaitingForTrust[offer.senderId] = offer
        trust(offer.senderId)
    }

    /** Starts comparing verification codes with a device. */
    fun trust(deviceId: String) {
        attempt { core.trustDevice(deviceId) }
    }

    /**
     * "Yes, they match" or "No". A code the other device asked to compare is
     * answered there, so closing it here only closes it.
     */
    fun answerVerification(matched: Boolean) {
        val prompt = verification ?: return
        verification = null
        if (!prompt.requestedByPeer) {
            attempt { core.confirmVerification(prompt.deviceId, matched) }
        }
    }

    fun cancel(item: TransferItem) {
        cancel(item.id)
    }

    /** Cancel, by transfer ID (from the transfer notification). */
    fun cancel(transferId: String) {
        attempt { core.cancelTransfer(transferId) }
    }

    /** Takes a finished card off the list. */
    fun dismiss(item: TransferItem) {
        if (item.isActive) {
            return
        }
        transfersById.remove(item.id)
        transfers = transfers.filter { it !== item }
    }

    fun untrust(deviceId: String) {
        attempt { core.untrustDevice(deviceId) }
    }

    fun block(deviceId: String) {
        if (attempt { core.blockDevice(deviceId) }) {
            onBlocked?.invoke(deviceId)
        }
    }

    /** A nearby device by ID, or null. */
    fun device(deviceId: String): DeviceItem? = devices.firstOrNull { it.id == deviceId }

    /** "Connect" on the address screen; returns false (with [lastError] set) if it failed straight away. */
    fun connect(address: String): Boolean {
        val trimmed = address.trim()
        if (trimmed.isEmpty()) {
            return false
        }
        return attempt { core.connectAddress(trimmed) }
    }

    /**
     * A scanned `passa://` QR code: scanning it in person is enough to trust
     * the device (protocol.md §7.4). Returns the device's ID, or null with
     * [lastError] set.
     */
    fun connectScanned(uri: String): String? = try {
        core.connectUri(uri.trim(), true)
    } catch (e: Exception) {
        lastError = Wording.message(e)
        null
    }

    fun rename(name: String) {
        val trimmed = name.trim()
        if (trimmed.isEmpty() || trimmed == thisDeviceName) {
            return
        }
        core.setDeviceName(trimmed)
        // The core applies settings on its own thread, so reading them back
        // now could still give the old value.
        thisDeviceName = trimmed
    }

    /** The receiving switch. (Not `setReceiving`, which is the property's setter on the JVM.) */
    fun switchReceiving(on: Boolean) {
        core.setReceiving(on)
        receiving = on
        onReceivingChanged?.invoke(on)
    }

    /** Receiving was switched on or off in Settings. */
    var onReceivingChanged: ((Boolean) -> Unit)? = null

    /**
     * Whether other devices see this one. Off while Passa can't receive
     * (in the background without a foreground service): they drop it at
     * once instead of showing it for another minute and a half.
     */
    fun setVisible(visible: Boolean) {
        core.setVisible(visible)
    }

    /** Wi-Fi joined, address changed: rediscover. */
    fun networkChanged() {
        core.networkChanged()
        refreshThisDevice()
    }

    /** Re-reads this device's name, receiving, folder, port and pairing link. */
    fun refreshThisDevice() {
        val me = core.thisDevice()
        thisDeviceName = me.name
        fingerprint = me.fingerprint
        shortFingerprint = me.shortFingerprint
        receiving = me.receiving
        receiveFolder = me.receiveFolder
        port = me.port
        pairingUri = core.pairingUri()
    }

    // Events

    internal fun handle(event: Event) {
        when (event) {
            is Event.DeviceFound -> upsert(event.device)
            is Event.DeviceUpdated -> upsert(event.device)
            is Event.DeviceLost -> devices = devices.filter { it.id != event.device }

            is Event.IncomingOffer -> {
                val offer = event.offer
                knownNames[offer.sender] = offer.senderName
                val item = transferFor(event.transfer, Direction.RECEIVING, offer.senderName, offer.sender, "Waiting for you to accept", waitingForAnswer = true)
                item.fileCount = offer.fileCount
                item.totalSize = offer.totalSize
                val prompt = OfferPrompt(
                    event.transfer, offer.sender, offer.senderName, offer.senderShortFingerprint,
                    offer.fileCount, offer.totalSize, offer.names, isTrusted(offer.sender),
                )
                offers = offers + prompt
                onOfferArrived?.invoke(prompt)
            }
            is Event.OfferAutoAccepted -> {
                val offer = event.offer
                knownNames[offer.sender] = offer.senderName
                val item = transferFor(event.transfer, Direction.RECEIVING, offer.senderName, offer.sender, Format.files(offer.fileCount))
                item.fileCount = offer.fileCount
                item.totalSize = offer.totalSize
            }
            is Event.OfferResolved -> {
                val transfer = event.transfer
                resolvedOffers.add(transfer)
                offers = offers.filter { it.transferId != transfer }
                offersWaitingForTrust.values.removeAll { it.transferId == transfer }
                onOfferClosed?.invoke(transfer)
                val item = transfersById[transfer]
                if (item != null && item.direction == Direction.RECEIVING) {
                    item.waitingForAnswer = false
                    if (event.accepted) {
                        item.apply(Wording.inProgress(Direction.RECEIVING, item.deviceName, Format.files(item.fileCount)))
                    }
                }
                onTransfersChanged?.invoke()
            }
            is Event.SendStarted -> transfersById[event.transfer]?.let { item ->
                item.fileCount = event.fileCount
                item.totalSize = event.totalSize
                val skipped = if (event.skipped.isEmpty()) "" else " · ${event.skipped.size} skipped"
                item.apply(
                    Wording.inProgress(
                        Direction.SENDING,
                        item.deviceName,
                        "${Format.files(event.fileCount)} · ${Format.size(event.totalSize)}$skipped",
                    ),
                )
            }

            is Event.TransferProgress ->
                transfersById[event.transfer]?.progress(event.bytesDone, event.bytesTotal, event.bytesPerSec)
            is Event.FileFinished -> {
                val failure = event.failure
                if (failure != null) {
                    transfersById[event.transfer]?.failedFiles?.add(FailedFile(event.path, failure))
                }
            }
            is Event.TransferFinished -> transfersById[event.transfer]?.let { item ->
                val facts = TransferFacts(
                    event.direction,
                    item.deviceName,
                    item.fileCount,
                    item.totalSize,
                    (System.nanoTime() - item.startedAtNanos) / 1e9,
                    item.failedFiles.toList(),
                    savedInText,
                )
                item.apply(Wording.finished(facts, event.outcome))
                hasActiveTransfers = transfers.any { it.isActive }
                onTransferEnded?.invoke(item)
                onTransfersChanged?.invoke()
            }

            is Event.VerificationCode -> {
                val prompt = VerificationPrompt(event.device, nameOf(event.device), event.code, event.requestedByPeer)
                verification = prompt
                onVerificationStarted?.invoke(prompt)
            }
            is Event.VerificationFinished -> {
                onVerificationEnded?.invoke(event.device)
                if (verification?.deviceId == event.device) {
                    verification = null
                }
                // The offer that started it is still waiting for an answer.
                val offer = offersWaitingForTrust.remove(event.device)
                if (offer != null && offer.transferId !in resolvedOffers) {
                    offers = listOf(offer.copy(senderTrusted = event.matched)) + offers
                }
            }
            is Event.TrustChanged -> {
                refreshTrusted()
                for (device in core.devices()) {
                    upsert(device)
                }
            }

            is Event.Error -> lastError = event.message
        }

        // Name, receiving and port changes don't have their own events.
        when (event) {
            is Event.Error, is Event.DeviceFound, is Event.TrustChanged -> refreshThisDevice()
            else -> {}
        }
    }

    // Helpers

    /** Runs a command; returns false (with [lastError] set) if it threw. */
    private fun attempt(command: () -> Unit): Boolean = try {
        command()
        true
    } catch (e: Exception) {
        lastError = Wording.message(e)
        false
    }

    private fun refreshTrusted() {
        val list = core.trustedDevices()
        for (device in list) {
            knownNames[device.id] = device.name
        }
        trustedDevices = list.map { TrustedItem.from(it) }
    }

    /** Trusted devices first, then by name. */
    private fun upsert(device: Device) {
        knownNames[device.id] = device.name
        devices = (devices.filter { it.id != device.id } + DeviceItem(device))
            .sortedWith(compareBy<DeviceItem> { !it.isTrusted }.thenBy(String.CASE_INSENSITIVE_ORDER) { it.name })
    }

    private fun add(item: TransferItem) {
        transfersById[item.id] = item
        transfers = listOf(item) + transfers
        hasActiveTransfers = true
        onTransfersChanged?.invoke()
    }

    private fun transferFor(
        id: String,
        direction: Direction,
        deviceName: String,
        deviceId: String,
        what: String,
        waitingForAnswer: Boolean = false,
    ): TransferItem = transfersById[id]
        ?: TransferItem(id, direction, deviceName, deviceId, what).also {
            it.waitingForAnswer = waitingForAnswer
            add(it)
        }

    /** Moves each event from the core's event thread to the main thread. */
    private class Listener(
        private val model: WeakReference<AppModel>,
        private val post: (() -> Unit) -> Unit,
    ) : EventListener {
        override fun onEvent(event: Event) {
            post { model.get()?.handle(event) }
        }
    }
}
