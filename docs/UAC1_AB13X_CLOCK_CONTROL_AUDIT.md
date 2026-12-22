# UAC1 AB13X endpoint clock-control audit

## Scope

Audit the UAC1 endpoint sampling-frequency control path against the AB13X playback descriptor evidence and USB Audio Class 1.0. This document records Flowery implementation and test evidence only.

## Descriptor evidence and fixture boundary

The physical AB13X capture identifies VID:PID `001f:0b21`, USB Full-Speed, and UAC1. Its complete raw descriptor set is 239 bytes: an 18-byte device descriptor plus a 221-byte configuration descriptor. The playback alternate is interface 1 / alternate 1, endpoint OUT `0x03`, adaptive synchronization, 384-byte maximum packet, stereo PCM with a 2-byte subslot and 16-bit resolution, and discrete 44,100/48,000 Hz rates. Its class-specific endpoint descriptor advertises Sampling Frequency Control. Interface 2 / alternate 1 is a separate capture path on endpoint IN `0x83`; it is not the playback endpoint and must not be used for the rate request.

The capture is preserved as `native/tests/fixtures/uac1_dac_001f_0b21.hex`. The existing `native/tests/fixtures/uac1_dac_001f_0b23.hex` remains the separate AB17X fixture. The two devices must not be conflated.

## UAC1 request audit

The current `UsbLibusbSession.setUac1SampleRate()` implementation sends endpoint-recipient class requests:

| Field | SET_CUR | GET_CUR |
|---|---:|---:|
| bmRequestType | `0x22` | `0xA2` |
| bRequest | `0x01` | `0x81` |
| wValue | `0x0100` | `0x0100` |
| wIndex | endpoint address | endpoint address |
| wLength | 3 | 3 |

For AB13X playback endpoint `0x03`, `wIndex=0x0003`. The three-byte Sampling Frequency Control parameter is encoded as unsigned 24-bit little-endian Hz. The implementation's byte order and request recipient/type match USB Audio Class 1.0 §5.2.3.2.1–§5.2.3.2.3: SET/GET endpoint controls use class-specific endpoint requests; the control selector is in the high byte of wValue; the endpoint address is in wIndex.

The inspected implementation also:
- rejects invalid endpoint addresses and frequencies above the UAC1 23-bit limit;
- requires the SET data stage to transfer all three bytes;
- issues GET_CUR after a complete SET_CUR;
- decodes the three-byte readback as little-endian;
- rejects a valid but different active rate instead of starting playback at the wrong clock.

A transfer count of three proves only that the control data stage transferred three bytes. It does not prove that the device accepted the requested frequency. GET_CUR is the decisive verification.

## Regression coverage

Added `parses_and_plans_the_captured_physical_ab13x_uac1_descriptor` to `native/src/usb_audio.rs` tests. It validates the exact fixture length and VID:PID, UAC1 identification, playback and capture endpoint separation, PCM16 layout, discrete rates, adaptive synchronization, packet size, and Sampling Frequency Control. It also verifies that the PCM16 44.1/48 kHz plans select OUT endpoint `0x03`, while 24-bit planning is rejected because this capture advertises only 16-bit playback.

Added `rejectsAb13x44100SetCurWhenGetCurRemainsAt48000` to `UsbLibusbSessionTest`. It models the observed AB13X case:
- SET_CUR requests 44,100 Hz on OUT endpoint 0x03;
- SET_CUR reports a complete three-byte transfer;
- GET_CUR reports 48,000 Hz;
- negotiation must fail with an explicit clock-mismatch diagnostic;
- the clock snapshot must remain `unconfirmed`, with requested 44,100 Hz and active 48,000 Hz.

The regression also asserts the complete raw control request fields, including `wIndex=0x0003` and `wLength=3`. Existing tests continue to cover successful 48 kHz negotiation, other mismatched readback, unavailable GET_CUR, and out-of-range requests. The descriptor regression fix and full CI passed on branch `try` at commit `4d73c76032a433918880167368647fe0ae7b6bb0` (CI run #4032).

## Physical evidence and interpretation

The additional physical log `ab13x-mp9d.log` was captured on 2026-12-22. It records four 44,100 Hz attempts on playback endpoint `0x03`. Every SET_CUR transferred all three bytes, but every GET_CUR returned 48,000 Hz, followed by `PLAYBACK_START_FAILED` and the explicit endpoint clock-mismatch exception. No 44.1 kHz stream was started.

The same log records two successful 48,000 Hz negotiations where SET_CUR and GET_CUR both reported 48,000 Hz. Both playback sessions reached natural EOF. Transfer summaries show matching expected and actual byte counts, zero transfer errors, zero packet errors, zero zero-padded frames, and zero ring-dry events.

The device path changed from `/dev/bus/usb/001/005` to `/dev/bus/usb/001/006`; Flowery re-probed the 239-byte descriptor set after the change and again selected interface 1 / alternate 1 / endpoint `0x03`. The subsequent 44,100 Hz attempt still read back 48,000 Hz, and a following 48,000 Hz attempt succeeded. All seven native sessions recorded in this log reached the native-drained close path. The log does not contain a kernel-level physical detach event, so the path change supports re-enumeration but does not independently prove the exact unplug timing.

These results establish that 44.1 kHz is not currently usable on this AB13X unit through the tested Flowery path, including after re-enumeration. They do not by themselves distinguish a DAC firmware limitation from a device-specific control implementation quirk. The inspected Flowery request fields match the UAC1 endpoint-control layout, so there is no evidence at present to justify changing the request constants or bypassing readback verification.

## Remaining work

- Keep rejecting 44,100 Hz for this device while GET_CUR reports 48,000 Hz; do not force the stream or mark the requested rate verified.
- If hardware-level diagnosis is required, capture USB bus transactions (setup packet and data-stage response) with a USB protocol analyzer to distinguish the device's control response from Android/libusb logging.
- Physical analog/bus-level validation remains separate from host-side request tests.
