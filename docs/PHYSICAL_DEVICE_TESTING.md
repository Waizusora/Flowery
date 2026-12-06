# Physical Device Testing

## Tested

Physical-device results reported on 2026-12-04.

### Speaker

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### Wired (AUX)

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### Bluetooth

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### USB Direct — UAC2

- Playback: PASS
- Play and Pause: PASS
- Gapless playback: PASS
- ReplayGain bypass: PASS

ReplayGain bypass is the expected USB Direct behavior and preserves the unmodified audio path.

### Output transitions

Output-transition behavior was tested across Speaker, Wired (AUX), Bluetooth, and USB Direct:

- Playback pauses when the output route changes: PASS
- Playback waits for an explicit manual Resume: PASS
- Playback restarts from the beginning of the track (0:00): PASS

### Not tested

- USB DAC UAC1 — not tested because compatible hardware was unavailable.
- SuperSpeed USB — not tested because compatible hardware was unavailable.
- UAC3 DAC — not tested because compatible hardware was unavailable.

### Lyrics files

- ASS sidecar parsing and display: PASS
- SSA sidecar parsing and display: PASS

ASS and SSA results were confirmed by the tester from the uploaded Flowery diagnostics log. This confirms that the files were discovered and parsed into lyric lines; it is not a claim that every ASS/SSA feature or styling directive is rendered.

## Test notes

- Results above reflect the physical tests reported by the tester.
- No ADB log capture was needed because no failures were reported.
- Device model, Android version, DAC model, source-file formats, and exact repetition counts were not recorded.
- Gapless results are the reported listening-test outcome. This report does not claim instrumented loopback/waveform verification or exhaustive coverage of every format/signature transition.
