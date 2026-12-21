# UAC1 AB13X endpoint clock-control audit

## Scope

Audit the UAC1 endpoint sampling-frequency control path against the AB13X playback descriptor evidence and USB Audio Class 1.0. This document distinguishes the AB13X physical capture from the checked-in AB17X fixture.

## Descriptor evidence and fixture boundary

The AB13X capture used for the MP-9D investigation advertises a Type I PCM playback alternate with discrete 44,100 Hz and 48,000 Hz rates and a class-specific AudioStreaming endpoint descriptor indicating Sampling Frequency Control. The playback OUT endpoint reported in the capture is `0x03`. The separate IN endpoint is not the playback endpoint and must not be used for the rate request.

The repository fixture `native/tests/fixtures/uac1_dac_001f_0b23.hex` belongs to VID:PID `001f:0b23` (AB17X), not AB13X (`001f:0b21`). It is therefore not valid evidence for AB13X descriptor parsing. A raw AB13X descriptor fixture should be added from the actual capture before claiming automated descriptor-level AB13X coverage.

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

Added `rejectsAb13x44100SetCurWhenGetCurRemainsAt48000` to `UsbLibusbSessionTest`. It models the observed AB13X case:
- SET_CUR requests 44,100 Hz on OUT endpoint 0x03;
- SET_CUR reports a complete three-byte transfer;
- GET_CUR reports 48,000 Hz;
- negotiation must fail with an explicit clock-mismatch diagnostic;
- the clock snapshot must remain `unconfirmed`, with requested 44,100 Hz and active 48,000 Hz.

Existing tests continue to cover successful 48 kHz negotiation, other mismatched readback, unavailable GET_CUR, and out-of-range requests.

## Physical evidence and interpretation

The MP-9D log showed repeated 44.1 kHz attempts with complete SET_CUR and GET_CUR transfers, but GET_CUR remained at 48,000 Hz, including after USB detach/re-enumeration. 48 kHz playback completed naturally. The user's separate-player test also required resampling to 48 kHz with bit-perfect disabled.

Together these results establish that 44.1 kHz is not currently usable on this AB13X unit through the tested playback paths. They do not by themselves distinguish a DAC firmware limitation from a device-specific control implementation quirk. The inspected Flowery request fields match the UAC1 endpoint-control layout, so there is no evidence at present to justify changing the request constants or bypassing readback verification.

## Remaining work

- Add the raw AB13X descriptor capture as a dedicated fixture and test that the playback alternate resolves endpoint 0x03 and advertises Sampling Frequency Control and both discrete rates.
- Run the new Android unit regression and full CI.
- If a rebuilt app is available, capture the raw setup fields and response bytes on hardware for 44.1 and 48 kHz. Do not force 44.1 kHz or mark it bit-perfect while readback remains 48 kHz.
- Physical analog/bus-level validation remains separate from host-side request tests.
