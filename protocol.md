# Protocol Specification

**Status:** Draft, version 1.0
**Name:** *Passa*. The name is part of the wire protocol: it appears in the mDNS service type, the UDP announcement magic, the pairing link scheme, the ALPN identifier, the verification code domain string, the certificate name and the temporary file extension. Changing any of them breaks compatibility with earlier versions.

This document describes how two devices discover each other, set up a secure connection and transfer files. It follows the decisions in [mission.md](mission.md): QUIC with TLS 1.3, self-signed device certificates with fingerprint pinning, protobuf messages, and mDNS discovery with fallbacks.

The key words **MUST**, **MUST NOT**, **SHOULD**, **SHOULD NOT** and **MAY** follow [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

---

## 1. Overview

```
 Sender                                             Receiver
   │                                                    │
   │  ◄──────── discovery (mDNS / UDP / QR) ─────────   │
   │                                                    │
   │  ───────── QUIC + TLS 1.3 handshake (mTLS) ──────► │
   │                                                    │
   │  ── control stream: Hello ───────────────────────► │
   │  ◄─────────────────────────────────────── Hello ── │
   │                                                    │
   │  ── Offer ───────────────────────────────────────► │
   │                       (user accepts, or sender is trusted)
   │  ◄──────────────────────────────── OfferResponse ─ │
   │                                                    │
   │  ══ file stream 1 (header + bytes) ══════════════► │
   │  ══ file stream 2 (header + bytes) ══════════════► │  up to 4 at a time
   │  ── FileDone(1, hash) ───────────────────────────► │
   │  ◄──────────────────────────────── FileResult(1) ─ │
   │  ...                                               │
   │  ◄────────────────────────────── TransferResult ── │
   │                                                    │
   │  ── connection close ────────────────────────────► │
```

- The **sender** is always the QUIC client and the **receiver** is always the QUIC server.
- Every connection is mutually authenticated. A device's identity is the fingerprint of its certificate's public key.
- One connection carries one **control stream** for messages, plus one **file stream** for each file.

---

## 2. Device identity

### 2.1 Key pair and certificate

- On first launch, each device generates an **Ed25519** key pair and keeps it in the platform's secure storage (Windows DPAPI / Credential Locker, the macOS/iOS Keychain, the Android Keystore).
- From that key, the device creates a **self-signed X.509 certificate**:
  - Subject CN: `passa-device`. The device name is **not** included, because it can change.
  - Validity: from now until 100 years from now. Validity dates are not checked (see 2.3).
- The device MAY create a new certificate at any time, as long as it keeps the same key pair. Its identity stays the same.

### 2.2 Fingerprint

```
fingerprint = SHA-256( DER-encoded SubjectPublicKeyInfo )
```

- The fingerprint is a 32-byte value and is the device's **permanent identity**.
- It is shown to users as the first 15 bytes in **Base32 (RFC 4648, no padding), in groups of 4** (24 characters, 120 bits), e.g. `MFRG-GZDF-MZTW-Q2LK-NNWG-23TP`. Short form (shown in transfer prompts): the first group only.
- The **device ID** used in discovery is the full fingerprint, encoded as unpadded base32 (lowercase).

### 2.3 Certificate validation

Normal CA validation does not apply here. Both sides MUST:

1. Require the peer to present a certificate (**mutual TLS**).
2. Check that the TLS handshake proves the peer holds the private key for that certificate. This is standard TLS 1.3 `CertificateVerify`.
3. Accept only Ed25519 keys.
4. Ignore the issuer, validity dates and extensions.
5. Compute the peer's fingerprint and pass it to the application layer. The application then decides what to do based on trust (§7).

When the sender connects to a device it found through discovery, it MUST check that the receiver's fingerprint matches the advertised device ID. If not, it MUST abort with `IDENTITY_MISMATCH`.

---

## 3. Discovery

A device listens for incoming connections and advertises itself whenever the app is running and its "receiving" setting is enabled. There are three ways to discover a device, tried in this order.

### 3.1 mDNS / DNS-SD (primary, all platforms)

- Service type: `_passa._udp.local.`
- Instance name: the device's user-visible name followed by its short fingerprint, e.g. `Joar's MacBook (MFRG)`, so two devices with the same name don't clash. At most 63 bytes; the name is shortened to fit.
- Host name: `passa-<first 16 characters of the device ID>.local.`, so it never clashes with the computer's own host name.
- SRV record: the device's hostname and its QUIC port.
- TXT record keys:

| Key | Example | Meaning |
|---|---|---|
| `v` | `1` | Major protocol version |
| `id` | `mfrggzdfmztwq2lk…` | Device ID (full fingerprint, base32) |
| `n` | `Joar's MacBook` | Device name, UTF-8, at most 63 bytes |
| `t` | `laptop` | Device type: `desktop`, `laptop`, `phone`, `tablet` |

On iOS, devices register and browse with `NWListener`/`NWBrowser` (Bonjour) and do not use the UDP fallback below.

### 3.2 UDP multicast and broadcast (fallback, not on iOS)

On networks where mDNS doesn't work, devices also use a small UDP announcement protocol.

- Multicast group: `239.255.70.70` (IPv4, organization-local scope), port `47471`.
- Each announcement is also sent to the subnet's broadcast address on the same port, for networks that drop multicast.
- Payload: a single `Announce` protobuf message (Appendix A), prefixed with the 4-byte magic number `PSA1`.
- When to send:
  - On startup and whenever the network changes, send `Announce` with `reply_requested = true`.
  - When an `Announce` with `reply_requested = true` arrives, reply with a unicast `Announce` (`reply_requested = false`) to the address it came from. Reply at most once per second to each device. (Replying only to new devices would miss a known device that restarted.)
  - Send announcements from a socket with its own random port, not from the shared port 47471, so unicast replies reach this app and not another process sharing that port.
  - While the app is in the foreground, send a periodic announcement every **30 s**.
- Ignore announcements with your own device ID, with the wrong magic number, or larger than **1,200 bytes**.
- Discovered devices expire after **90 s** without a new announcement.
- When a device stops advertising (it closes, receiving is turned off, or a phone app leaves the screen and can't receive in the background), it sends one `Announce` with `leaving = true` and `reply_requested = false` the same way. Receivers drop that device's UDP sighting at once instead of waiting for it to expire, like an mDNS goodbye (TTL 0). A device that can't send it (it crashed, or lost the network) still expires after 90 s.

> This UDP announcement is unauthenticated. It is only a hint about where to connect. The actual identity check happens during the TLS handshake (§2.3).

### 3.3 Manual entry and QR code (last resort, all platforms)

- **Manual entry:** the user types `host[:port]`. There is no expected fingerprint, so the connection is treated like any device that isn't trusted yet (§7).
- **QR code:** the receiver can show a QR code containing:

  ```
  passa://connect?v=1&h=192.168.1.20&h=fe80::1%253&p=47470&id=<device-id>
  ```

  `h` MAY be repeated, once for each address. An IPv6 scope (after `%25`) SHOULD be the interface number, since interface names differ between devices; receivers also accept a name that exists locally. A receiver that can't use an `h` value skips it. Unknown parameters are ignored. When a device connects using a QR code, it MUST check the receiver's fingerprint against `id`. Because the QR code was scanned in person, the sender MAY offer to mark the receiver as trusted right away, without the verification code in §7.3.

---

## 4. Transport

### 4.1 QUIC configuration

| Parameter | Value |
|---|---|
| Implementation | `quinn` (Rust) |
| Default port | `47470/udp`. If it's taken, use any free port and advertise that one. |
| ALPN | `passa/1`. The major version is part of the ALPN identifier. |
| TLS | 1.3 only, mutual authentication, Ed25519 (§2.3) |
| Idle timeout | 30 s |
| Keep-alive interval | 10 s |
| Max concurrent bidirectional streams | 1 (the control stream) |
| Max concurrent unidirectional streams | 8 (file streams) |
| 0-RTT | **Disabled**, because it can be replayed. |

The sender listens on both IPv4 and IPv6 where available, and SHOULD try every advertised address in parallel. It uses the first one that completes a handshake ("happy eyeballs").

### 4.2 Blocked UDP

There's no TCP fallback in v1. If discovery finds a device but the QUIC handshake doesn't complete within **5 s** on any address, the sender MUST show a clear error explaining that a firewall may be blocking the connection.

To keep a TCP + TLS fallback possible later, this protocol uses only ordered byte streams and connection close. It MUST NOT depend on QUIC datagrams, 0-RTT or connection migration.

---

## 5. Framing

### 5.1 Control stream

- The sender opens exactly one bidirectional stream right after the handshake. This is the control stream.
- Each message is sent as a **4-byte big-endian unsigned length** followed by that many bytes of an encoded `Envelope` protobuf message (Appendix A).
- Maximum message size: **16 MiB**. If a message claims to be larger, the receiving side MUST close the connection with `PROTOCOL_ERROR`.
- Messages are processed in order.

### 5.2 File streams

- The sender opens one unidirectional stream for each file.
- Each stream begins with a length-prefixed `FileHeader` message, framed the same way as control messages, followed by the raw file bytes until the stream ends (FIN).
- A `FileHeader` is small (under 100 bytes in v1). A receiver MAY reject a header larger than **64 KiB** with `PROTOCOL_ERROR`, so a peer can't make it buffer 16 MiB for every stream.
- Directories and empty files are created from the `Offer` alone. They don't get a file stream.

---

## 6. Session flow

### 6.1 Hello and version negotiation

1. Both sides send `Hello` as their first control message. The sender sends first; the receiver sends its `Hello` when the sender's arrives.
2. `Hello.protocol_version` is the **minor** version. The major version has already been agreed through ALPN. Each side uses `min(own, peer)` minor version.
3. `Hello.capabilities` is a list of optional features, as strings (e.g. `"resume"`). A feature is only used if both sides list it. v1.0 defines no capabilities.
4. If a side receives any other message before `Hello`, it MUST close the connection with `PROTOCOL_ERROR`.
5. If `Hello` hasn't arrived within **10 s**, close the connection with `TIMEOUT`.
6. After `Hello`, an `Envelope` whose message type is unknown (from a newer protocol version) MUST be ignored. Before `Hello`, it is a `PROTOCOL_ERROR` like any other message.

### 6.2 Offer

After the receiver's `Hello` arrives, the sender sends exactly one `Offer` per connection. If the receiver doesn't get the `Offer` within **10 s** of its `Hello`, it closes the connection with `TIMEOUT`.

- `transfer_id`: 16 random bytes.
- `entries`: every file and directory being sent. For each one:
  - `entry_id`: a unique `uint32` within this transfer.
  - `path`: a relative path with `/` separators (see §8).
  - `kind`: `FILE` or `DIRECTORY`.
  - `size`: the file size in bytes (0 for directories).
  - `modified_unix_ms`: optional, preserved if the receiver can.
- `total_size`, `total_count`: both MUST match the sum and count of `entries`.

The receiver MUST check that the offer is valid before showing it to the user. If it is not valid, it answers `OfferResponse` with `INVALID_OFFER`. An offer is invalid if:

- `transfer_id` is not exactly 16 bytes;
- it has no entries;
- two entries have the same `entry_id`;
- an entry's `kind` is unspecified or unknown;
- a directory has a non-zero `size`;
- any path breaks the rules in §8.1;
- the sizes add up to more than 2⁶⁴ − 1, or `total_size` or `total_count` doesn't match the entries.

The sender SHOULD check its own offer with the same rules before sending it.

### 6.3 Accepting

- **Sender is trusted:** the receiver accepts immediately.
- **Otherwise:** the receiver shows a prompt with the sender's name, short fingerprint, number of files, total size and the first few file names. The user can Accept or Decline.
- The receiver sends `OfferResponse` with `ACCEPTED`, `DECLINED`, `BUSY` (already receiving a transfer from this sender, or rate-limited, §11), or `INSUFFICIENT_SPACE`.
- If the user doesn't answer within **120 s**, the receiver sends `DECLINED` with reason `TIMEOUT`.
- If the response is anything but `ACCEPTED`, the sender closes the connection with `OK`. A status the sender doesn't know (from a newer version) counts as `DECLINED`.
- If the sender gets no `OfferResponse` within **130 s** of sending the `Offer`, it closes the connection with `TIMEOUT`. This is longer than the receiver's prompt timeout, so the receiver's `DECLINED` normally arrives first.

### 6.4 Sending files

1. The sender opens file streams in `entry_id` order, with at most **4 streams open at once**.
2. Each file stream starts with a `FileHeader` containing `transfer_id`, `entry_id` and `offset` (always 0 in v1.0).
3. While streaming, the sender computes a **BLAKE3** hash of the file's contents. When the stream ends, it sends `FileDone { entry_id, blake3 }` on the control stream.
4. The receiver:
   - writes the incoming bytes to a temporary file (`<name>.passapart`) in the destination folder;
   - checks that exactly `size` bytes were received and that the hash matches;
   - then atomically renames the temporary file to its final name (§8.3);
   - and replies with `FileResult { entry_id, OK | HASH_MISMATCH | SIZE_MISMATCH | WRITE_FAILED }`.
5. Directories and empty files have no stream. Once the offer is accepted, the receiver creates them and sends a `FileResult` for each one too, so **every entry gets exactly one `FileResult`**.
6. If a single file fails, the transfer continues with the others. v1 does not retry files.

`FileDone` and the end of the file's stream may arrive in either order. The receiver verifies the file once it has both.

**Failures:**

- If reading a file fails on the sender (`READ_FAILED`), or the file changes on the sender's disk while it's being sent so the bytes and hash may not match the declared size (`SOURCE_CHANGED`), the sender MUST reset that file's stream and send `FileDone` with that `error` and an empty hash. The receiver discards the file and replies with a `FileResult` carrying the same error.
- If the receiver can't write a file, it stops the stream with `WRITE_FAILED`, discards the file and sends `FileResult` with `WRITE_FAILED`, possibly before the sender has sent `FileDone`. The sender then stops sending that file and continues with the next.
- A `FileResult` that reports success for a file whose `FileDone` hasn't been sent yet is a `PROTOCOL_ERROR`.
- A `FileError` value the receiver doesn't know (from a newer version) counts as a failure, never as success.

### 6.5 Completion

- When every entry has a `FileResult`, the receiver sends `TransferResult` with how many files succeeded and failed. The counts MUST match the `FileResult`s; if they don't, the sender closes with `PROTOCOL_ERROR`.
- The sender then closes the connection with code `0` (`OK`).
- **Lingering:** after its last message (a `TransferResult`, or an `OfferResponse` that isn't `ACCEPTED`), the receiver does not close the connection itself, because closing at once could lose that message. It waits up to **10 s** for the sender to close, then closes with `OK`.

### 6.6 Cancellation

- Either side can send `Cancel { reason }` at any time after its `Hello`, then close the connection with code `CANCELLED`. The side that receives `Cancel` also closes with `CANCELLED`.
- A receiver that cancels before the `Offer` arrives doesn't know the `transfer_id` yet, so it sends `Cancel` with an empty `transfer_id`. A receiver that cancels before sending its `Hello` just closes with `CANCELLED`.
- The receiver MUST delete all `.passapart` files for the transfer. Files already completed are kept.
- If the connection drops before `TransferResult`, both sides treat the transfer as cancelled.

### 6.7 Progress

There are no progress messages. Each side calculates progress from the bytes it has sent or received, compared with `total_size`.

---

## 7. Trust

### 7.1 Trust store

Each device stores a local list of trusted devices. Each entry contains: the fingerprint, the last known name, when the device was trusted, and when it was last seen. Trust works **one way**: if A trusts B, A automatically accepts files from B, but not the other way round.

### 7.2 What trust means

| Peer state | Incoming offer |
|---|---|
| Trusted (fingerprint is in the trust store) | Accepted automatically, with a notification |
| Unknown | The user is asked (§6.3) |
| Blocked (optional user action) | Declined automatically. The user is not notified. |

A blocked device MUST NOT be able to tell it's blocked. The receiver answers `DECLINED` with `DECLINE_REASON_USER`, as if the user had pressed Decline, after a random pause of 2 to 6 seconds, and before checking anything else about the offer (such as free space). Blocked is recorded only in the receiver's own trust store. `DECLINE_REASON_BLOCKED` is never sent.

A device's name is only for display. **Trust is always based on the fingerprint**, never the name.

### 7.3 Verification code for marking a device as trusted

To protect against an attacker on the same network intercepting the first connection, the user is shown a **6-digit verification code** when they mark a device as trusted (unless trust came from a QR code, §3.3):

```
code = uint32_be( SHA-256( "passa-sas-v1" ‖ min(fp_a, fp_b) ‖ max(fp_a, fp_b) )[0..4] ) mod 1 000 000
```

The exchange happens on the control stream of an existing connection, at any time after `Hello`:

1. The device whose user wants to trust the peer (A) sends `TrustRequest` and shows the code.
2. The peer (B) shows the same code when the `TrustRequest` arrives.
3. A's user compares the two screens and confirms whether the codes match. A sends `TrustConfirm { matched }`, and B stops showing the code.
4. If they matched, A adds B to its trust store. Trust is one way (§7.1), so B's trust store doesn't change.

If an attacker were intercepting the connection, the fingerprints on each side would differ, so the codes would not match. A `TrustConfirm` without an earlier `TrustRequest`, or a second `TrustRequest` while one is pending, is a `PROTOCOL_ERROR`.

Test vectors (fingerprints as hex):

| `fp_a` | `fp_b` | Code |
|---|---|---|
| `00` × 32 | `ff` × 32 | `197813` |
| `01` × 32 | `02` × 32 | `909848` |
| ASCII `0123456789abcdef0123456789abcdef` | ASCII `fedcba9876543210fedcba9876543210` | `093329` |

---

## 8. File system safety

### 8.1 Path rules

Receivers MUST reject an offer (`INVALID_OFFER`) if any path:

- is empty, absolute, or starts with `/`, `\`, a drive letter (`C:`) or a UNC prefix;
- contains a `..` or `.` component, an empty component, a `\` character, or a NUL or control character;
- has a component longer than 255 UTF-8 bytes, or is longer than 4,096 bytes in total;
- is not in Unicode NFC form;
- is the same as another path in the offer, ignoring case;
- is inside a path that another entry declares as a file (e.g. a file `a` and an entry `a/b`), ignoring case.

### 8.2 Platform-specific name fixes

When writing files, the receiver replaces characters the local file system can't store (e.g. `<>:"|?*` on Windows) with `_`. It also renames reserved Windows names (`CON`, `NUL`, `COM1`, …) by adding `_` after them. The offer is still treated as valid.

### 8.3 Name conflicts

If a file already exists at the final path, the receiver MUST NOT overwrite it. Instead it adds ` (1)`, ` (2)`, … before the extension. The same applies to a top-level folder in the transfer.

### 8.4 Disk space

Before accepting, the receiver SHOULD check that `total_size` plus a 1% margin fits in the destination folder. If it doesn't, it responds `INSUFFICIENT_SPACE`.

---

## 9. Error codes

### 9.1 Connection close codes (QUIC application error codes)

| Code | Name | Meaning |
|---|---|---|
| `0x00` | `OK` | Normal close |
| `0x01` | `PROTOCOL_ERROR` | Malformed or unexpected message |
| `0x02` | `IDENTITY_MISMATCH` | The fingerprint doesn't match the expected device ID |
| `0x03` | `CANCELLED` | Cancelled by the user or the app |
| `0x04` | `TIMEOUT` | No `Hello` or user response in time |
| `0x05` | `INTERNAL_ERROR` | An unexpected local failure |

### 9.2 Stream reset codes

| Code | Name | Meaning |
|---|---|---|
| `0x10` | `FILE_CANCELLED` | The file was skipped or the transfer was cancelled |
| `0x11` | `SOURCE_CHANGED` | The file changed on the sender while it was being sent |
| `0x12` | `WRITE_FAILED` | The receiver couldn't write the file |

---

## 10. Versioning

- **Major version** (ALPN `passa/N`): only changes for breaking changes. A device MAY support several major versions by offering several ALPN identifiers.
- **Minor version** (`Hello.protocol_version`): only adds features, and they are gated by `capabilities`.
- Protobuf rules: never reuse or renumber a field, never change a field's type, and ignore unknown fields. Fields that are no longer used MUST be marked `reserved`.

---

## 11. Security considerations

- **Confidentiality and integrity:** all traffic after discovery is protected by TLS 1.3. Each file also has an end-to-end BLAKE3 check, which catches errors on disk and bugs.
- **Discovery leaks metadata:** mDNS and UDP announcements reveal the device name and ID to anyone on the network. Users can turn off receiving, which stops all advertising.
- **Spoofed goodbyes:** anyone on the network can send an mDNS goodbye or a `leaving` announcement with another device's ID, hiding it from the device list until its next announcement (at most 30 s later). Discovery is only a hint, so this can't redirect a transfer; the same is already possible by spoofing mDNS.
- **Blocking is invisible:** a blocked sender's offers are declined the way a person would decline them (§7.2), so blocking someone doesn't tell them, and they can't probe whether they're blocked.
- **Spam and denial of service:** a receiver MUST show at most one pending prompt per sender fingerprint, and SHOULD limit unknown senders to 3 offers per minute. Further offers are automatically answered `BUSY`.
- **Resource limits:** the 16 MiB message limit, the cap on concurrent streams and the 120 s prompt timeout limit how much memory and time a malicious sender can consume.
- **Key compromise:** if a device's private key is stolen, an attacker can impersonate it. Users can remove trust for that device. Resetting the app creates a new identity.
- **No forward secrecy problem:** TLS 1.3 uses ephemeral key exchange, so a stolen identity key doesn't expose past transfers.

---

## 12. Planned for later versions

| Feature | Notes |
|---|---|
| Resuming transfers | The `FileHeader.offset` field already exists. A `"resume"` capability will let the receiver report how many bytes it already has. |
| TCP + TLS fallback | The same framing over TLS-over-TCP, using several TCP connections in place of file streams (§4.2). |
| Accepting part of an offer | `OfferResponse.accepted_entry_ids`, for choosing which files to receive. |

---

## Appendix A: Protobuf schema

The message schema is in [`proto/passa/v1/passa.proto`](proto/passa/v1/passa.proto). That file is the source of truth for message and field definitions. This document describes how and when each message is used.
