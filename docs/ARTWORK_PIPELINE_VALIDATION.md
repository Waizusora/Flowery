# Artwork Pipeline Validation

Flowery keeps artwork decoding off the audio rendering path and uses two bounded
in-memory LRU caches for different consumers:

- **MediaSession / notification / lock screen:** `AlbumArtworkDecoder` limits
  embedded artwork to 320 px on its largest dimension and a 2 MiB bitmap cache.
- **Now Playing:** `NowPlayingArtworkLoader` decodes at the requested display
  resolution, clamped to 256–2048 px, with a separate 32 MiB bitmap cache.
- Both decoders reject empty or oversized encoded payloads, invalid image bounds,
  dimensions above 12,000 px, and images above 100 million source pixels.
- Artwork retrieval and decoding run on metadata or IO dispatchers, not the audio
  rendering thread. Track-generation checks prevent metadata from a superseded
  play request from being published.
- On track selection, the Activity clears the previous artwork immediately.
  The service also clears its MediaSession artwork before publishing initial
  metadata for the new track.

## Automated validation

`ArtworkPipelineTest` runs as an Android instrumentation test and verifies:

- MediaSession artwork is bounded to 320 px and reused from its content-keyed cache.
- Now Playing honors the requested resolution and keeps separate cache entries
  for different target sizes.
- Malformed image data is rejected safely.

Run the normal CI workflow to execute the instrumentation suite.

## Physical-device validation

1. Play tracks with distinct embedded covers, then skip rapidly through the queue.
2. Verify the notification, lock screen, and Now Playing never show the prior
   track's cover after the new track identity is visible.
3. Repeat with a track that has no embedded artwork; the placeholder must appear
   rather than retaining the previous cover.
4. Repeat with a large, high-resolution cover and confirm playback remains
   uninterrupted while artwork appears asynchronously.
5. Repeat with a CUE sheet and playlist virtual entries that share one source URI.
6. Capture `FloweryDiagnostics` logs and note device model, Android version,
   and output route.

The instrumentation tests validate decoding and cache behavior, not OEM-specific
SystemUI rendering. Physical-device checks remain required before declaring the
MediaSession artwork path fully validated.
