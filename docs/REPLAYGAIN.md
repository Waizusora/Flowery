# ReplayGain processing contract

Flowery applies ReplayGain to decoded PCM on the Android-managed AAudio playback path. USB Direct deliberately bypasses ReplayGain processing so the decoded samples are not modified before they are sent to the USB audio device.

## Session lifecycle

ReplayGain settings are process-wide native playback configuration. The application reads the persisted preferences and applies them to the native engine:

- when a prefetched decoder/session is prepared;
- again when a playback worker adopts either a newly opened or prefetched decoder/session.

The second application is intentional. A prepared resource may have been created before a route transition or before the user resumes playback, so the playback owner must refresh the native configuration immediately before adopting it. The normal, non-prefetched decoder path follows the same rule.

An output-device transition restarts the current track at position zero and requires an explicit user resume. The reopened session reapplies the current ReplayGain preferences. A transition to USB Direct still bypasses gain processing; a transition back to AAudio applies the persisted settings again.

Applying preferences during session startup does not change ReplayGain metadata parsing, gain planning, peak limiting, PCM arithmetic, or the USB Direct bit-perfect contract.

## Regression coverage

- `ReplayGainPreferencesTest` verifies safe preference bounds, forwarding of the selected mode/preamp/clipping configuration, and propagation of native application failures.
- Native `replay_gain` and PCM tests cover metadata planning, track/album selection, preamp, peak prevention, integer/float PCM scaling, saturation, and invalid input handling.

CI tests validate configuration and deterministic processing. They do not replace listening/loopback validation on the target Android device and DAC.
