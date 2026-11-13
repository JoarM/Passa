# Roadmap

Planned work and follow-ups that have come up during design. For product goals see [mission.md](mission.md). For the protocol see [protocol.md](protocol.md).

## Naming

- [ ] **Choose the product name and replace the placeholder "Ferry".** Do this before the first public release, because the name is part of the wire protocol and changing it later breaks compatibility. Places that use it:
  - mDNS service type `_ferry._udp` (protocol.md §3.1)
  - UDP announcement magic `FRY1` (§3.2)
  - QR code URI scheme `ferry://` (§3.3)
  - ALPN `ferry/1` (§4.1)
  - Temporary file extension `.ferrypart` (§6.4)
  - Verification code domain string `"ferry-sas-v1"` (§7.3)
  - Certificate CN `ferry-device` (§2.1)
  - Protobuf package `ferry.v1` and the `proto/ferry/` folder

  Also check that the new name doesn't clash with an existing mDNS service type.

## Protocol

- [ ] **Check the estimated numbers through testing.** These were set without measurements and should be tested on real devices and networks:

  | Value | Current | Section |
  |---|---|---|
  | QUIC port | `47470/udp` | §4.1 |
  | Multicast group / port | `239.255.70.70:47471` | §3.2 |
  | Announcement interval / expiry | 30 s / 90 s | §3.2 |
  | QUIC idle timeout / keep-alive | 30 s / 10 s | §4.1 |
  | QUIC handshake timeout | 5 s | §4.2 |
  | Hello timeout | 10 s | §6.1 |
  | User prompt timeout | 120 s | §6.3 |
  | Concurrent file streams | 4 | §6.4 |
  | Max control message size | 16 MiB | §5.1 |
  | Rate limit for unknown senders | 3 offers/min | §11 |

  Also check that the port and multicast group aren't already used by other common software. Consider registering the port with IANA once the name is final.

- [ ] **Define how to trust a device outside a transfer.** Right now verification codes (§7.3) are only compared during a transfer, over its control stream. Users should also be able to trust a device from the device list without sending anything. Likely approach: a connection that sends only `Hello` followed by `TrustRequest` / `TrustConfirm`, with no `Offer`. This means relaxing the rule in §6.2 that each connection carries exactly one `Offer`. Also decide whether trusting a device should offer to set up trust in the other direction too.

## Bindings

- [ ] **Manage the UniFFI version.** `uniffi-bindgen-cs` (the C# generator for Windows) lags behind new UniFFI releases, so the whole workspace has to pin `uniffi` to a version it supports (architecture.md §9). Swift and Kotlin can't use newer UniFFI features until the C# generator catches up.
  - Pin the exact `uniffi` version in the workspace `Cargo.toml`, and the `uniffi-bindgen-cs` version in the build scripts, with a comment explaining why.
  - Before upgrading UniFFI, check that a compatible `uniffi-bindgen-cs` release exists, and run the binding tests on all platforms (architecture.md §8).
  - Avoid UniFFI features the C# generator doesn't support (e.g. async functions). This is already the plan, since the API uses synchronous commands and an event listener.
  - If `uniffi-bindgen-cs` stops being maintained, the fallback is csbindgen with a hand-written C ABI layer for Windows only.

## Protobuf tooling

- [x] **Add a `buf.yaml` config.** Added with the Rust workspace: `STANDARD` lint rules and `FILE` breaking-change rules. `buf lint` passes.
- [ ] **Run `buf lint` and `buf breaking` in CI.** No CI exists yet. The breaking-change check should compare against the main branch (`buf breaking --against '.git#branch=main'`) and enforces the rules in protocol.md §10.
- [x] **Decide how to handle `FILE_ERROR_NONE`.** Renamed to `FILE_ERROR_UNSPECIFIED`, which means success (no error), so it follows buf's default lint rules with no exceptions.
