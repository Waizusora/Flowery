# UAC2 Native DSD Android Integration

## Scope and safety boundary

This document describes the schema-v2 UAC2 Native DSD path from the Android
planner to the native libusb isochronous producer. It covers software
integration and synthetic regression coverage; it does not certify a physical
DAC or enable arbitrary UAC2 RAW_DATA alternates.

The production UAC2 Native DSD profile registry in
`native/src/dsd_uac2_profiles.rs` is intentionally empty. A UAC2 RAW_DATA
descriptor identifies uninterpreted data, but does not define DSD word packing,
bit order, or the relationship between the DSD source rate and USB transport
clock. The planner must therefore refuse live Native DSD unless an exact
VID/PID/interface/alternate profile has been independently validated.

The existing physical USB Direct UAC2 playback results in
[PHYSICAL_DEVICE_TESTING.md](PHYSICAL_DEVICE_TESTING.md) cover the tested UAC2
playback path; they do not establish UAC2 Native DSD packing or profile
compatibility.

## Session-to-transfer contract

1. The Rust planner resolves an exact device profile against the parsed UAC2
   RAW_DATA alternate, endpoint geometry, feedback association, and descriptor
   clock topology. It emits a schema-v2 metadata object only after the profile
   and descriptor candidate validate.
2. Android validates schema version 2 and passes the metadata through the USB
   session. It checks the metadata clock path against the exact clock path used
   by Android's negotiation code; a mismatch rejects the plan.
3. Immediately before clock negotiation, Android rechecks the connected
   device identity and rereads the raw configuration descriptor snapshot.
   VID/PID and descriptor bytes must match the session's original snapshot.
4. The native start boundary receives the schema-v2 JSON, descriptor snapshot,
   and connected VID/PID. It revalidates the schema against descriptors, resolves
   the exact production profile, and compares the endpoint, packet size,
   interval, feedback endpoint tuple, transport rate, channels, valid bits, and
   subslot width with the requested transfer.
5. libusb independently reads the opened device descriptor and checks its live
   VID/PID against the profile before creating the stream worker.

The internal JNI transport discriminator for profile-driven UAC2 Native DSD is
`6`. It is a Flowery implementation detail, not a USB Audio descriptor value.
It is deliberately distinct from the existing UAC3 Native DSD and DoP
discriminators.

## Clock negotiation

The Android session uses the clock path represented by the validated schema-v2
metadata. Before any isochronous transfer is enabled, negotiation:

- queries Clock Source GET_RANGE and requires the requested source frequency
  to be advertised;
- reads Clock Selector GET_CUR and changes the selected pin only when the
  selected path cannot produce the requested rate and the selector is
  host-programmable;
- reads Clock Multiplier numerator and denominator and verifies that the
  requested transport rate maps exactly to a source clock rate;
- reads the Clock Source current rate, writes SET_CUR only when permitted and
  required, then verifies the resulting rate with GET_CUR;
- records the prior selector/source state and restores it if native stream
  startup fails.

The UAC2 descriptor parser rejects reserved Clock Selector and Clock Multiplier
control encodings. The metadata validator also rejects unsupported Clock Source
frequency-control encodings. An absent Type I sample-rate list is not treated as
proof that a rate is supported: UAC2 rate authority is deferred to the live
Clock Source GET_RANGE request.

If clock rollback fails, the failure is marked fatal. Automatic PCM fallback is
then blocked so the application does not continue on a device whose clock state
could not be restored.

## Serializer and producer

The validated profile configures the DSD decoder's UAC2 output plan. The
bounded USB producer then uses the profile-selected serializer:

- ByteInterleaved
- Word16Le
- Word32Le
- Word32Be
- MostSignificantBitFirst or LeastSignificantBitFirst bit order

The serializer preserves incomplete subslot groups across producer chunks and
rejects truncated groups at EOF. The decoder setup checks the actual DSD source
rate against the profile clock divisor and the negotiated transport rate, as
well as channels, bit resolution, subslot width, and a non-zero OUT endpoint.
A PCM source is rejected on Native DSD or DoP transport modes.

The native worker reports startup success only after producer/serializer
configuration, transfer-ring setup, and initial transfer preparation have
completed. If startup fails after any transfer was submitted, the worker
continues through its cancellation and drain path before returning the error
to JNI. This makes the clock rollback and Auto-mode PCM fallback transaction
synchronous with the actual producer setup rather than merely with thread
creation.

In Auto mode, a recoverable Native DSD start failure may fall back to the DSD
to PCM path after the source position is restored. A fatal clock rollback
failure never falls back. Explicit Native DSD selection and explicit DoP
selection do not silently change transport modes.

## Device-specific profile qualification manifest (Stage 38)

Stage 38 adds a strict JSON manifest contract in
`schemas/uac2-native-dsd-profile-v1.schema.json` and the Rust validator in
`native/src/dsd_uac2_profile_manifest.rs`. The manifest records the exact
VID/PID, AudioStreaming interface and alternate, channel/subslot/bit geometry,
packing, bit order, clock divisor, qualification status, and evidence
references. Unknown fields are rejected, the input is bounded to 16 KiB, and
the descriptor digest must be a lowercase 64-character SHA-256 value.

Only `physical_verified` manifests are eligible for resolution;
`bench_only` manifests are rejected. The resolver compares the manifest
digest with the live descriptor digest supplied by its caller, then delegates
to the existing descriptor/clock profile resolver. The caller must calculate
that digest from the exact raw configuration-descriptor snapshot being
validated; a digest copied from manifest input is not sufficient. Evidence
references are identifiers for the qualification artifacts and still require
independent human review—they are not cryptographic proof of the packing,
bit-order, clock-ratio, or physical-test claims.

This validator is qualification infrastructure, not a production profile
registry entry or a device authorization mechanism. It is not yet wired into
the production planner, and the production UAC2 Native DSD registry remains
empty. No device is enabled merely by supplying a manifest.

Regression tests cover successful matching resolution, bench-only and missing
evidence rejection, invalid schema/digest/packing and unknown-field rejection,
descriptor and live-clock mismatch, and the 16 KiB input bound. CI run
[#49096820739](https://github.com/Waizusora/Flowery/actions/runs/49096820739)
passed on branch `try` at commit
`7d88aafed4c39722c553c52f800c8094eafe649d`.

## Regression coverage

Synthetic tests cover:

- schema-v2 metadata arithmetic and exact profile tuple matching;
- rejection of mismatched packing, bit order, clock divisor, VID/PID, and
  descriptor topology;
- serializer output for byte-interleaved, 16-bit little-endian, 32-bit
  little-endian, 32-bit big-endian, and both bit orders;
- producer setup rejecting a mismatched transport rate and an invalid IN
  endpoint;
- UAC2 Clock Selector and Clock Multiplier reserved control encodings;
- equality between schema-v2 clock-path entities/steps and the Android
  negotiation topology;
- recoverable PCM fallback versus fatal rollback behavior;
- worker startup/transfer-drain handling and existing USB producer regressions.

CI run [#49085199058](https://github.com/Waizusora/Flowery/actions/runs/49085199058)
passed on branch `try`: native Rust unit tests, Android-target Clippy,
Android native compilation, JNI declaration checks, Kotlin/JVM unit tests,
debug/release APK builds, Android lint, and emulator instrumentation tests.

## Remaining validation

- [ ] Add a device-specific production profile only after obtaining and
      independently verifying the DAC's packing, bit order, clock divisor,
      descriptor association, and supported rates.
- [ ] Run UAC2 Native DSD playback on that physical DAC. Capture the descriptor
      set and clock-control exchange, then verify bitstream continuity and
      transport error counters.
- [ ] Confirm Auto-mode PCM fallback and fatal rollback behavior on hardware
      where clock negotiation can be safely exercised.

Host CI and Android emulator tests do not replace these physical USB DAC tests.
