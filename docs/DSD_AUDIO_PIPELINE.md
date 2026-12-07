# Flowery DSD Audio Pipeline

## Scope

This document tracks the native Rust DSD pipeline. DSD playback is not yet wired
into the Android playback session or USB/AAudio output backends.

## Production dependencies

| Crate | Pinned version | Purpose | License |
| --- | --- | --- | --- |
| `dsd-file` | 0.1.0 | Streaming DSF and DSDIFF/DFF reader | MIT OR Apache-2.0 |
| `dsd-pcm` | 0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | MIT OR Apache-2.0 |

`dsd2pcm` is not a production dependency. It may be consulted as an independent
algorithm/reference implementation during later validation, but it is not part
of the runtime dependency graph.

## Container reader contract

`native/src/dsd_file_reader.rs` wraps `dsd-file` and exposes bounded borrowed
chunks from any Rust `Read` source.

- DSF and uncompressed DSDIFF/DFF data are normalized to channel-interleaved,
  MSB-first bytes.
- DSF's planar channel blocks and LSB-first bit order are normalized by
  `dsd-file`; Flowery must not reverse those bytes a second time.
- DST-compressed DFF frames remain a distinct `DstFrame` chunk. They must not
  be passed directly to `dsd-pcm`, DoP packing, or a native DSD USB transport.
- Chunk borrows remain valid until the next reader call. Consumers should process
  each chunk before requesting the next one, avoiding a whole-track allocation.
- The reader does not seek. Seeking requires a seekable source and a container
  offset/frame index; that is a separate playback-session responsibility.

The upstream reader validates header sizes and bounds its working block/frame
allocations. Its documented compatibility limits still apply: one to six
channels, raw 1-bit DSF/DFF or DST DFF, and no DSF multibit formats or DSDIFF
edit-master markers.

## DST limitation

The reader identifies DST-compressed DFF and yields compressed DST frames, but
this stage does not decode them. A later DST stage must integrate a decoder and
explicitly handle its known compatibility limits, including segmented DST frames
and optional DSDIFF DSTC checksum verification. Until that work is complete,
DST files must not enter a playback path that expects raw DSD.

## Output routing contract

The planned resolver order is:

1. Native DSD when the connected USB DAC and negotiated interface support the
   exact DSD rate, channel layout, and transport.
2. DoP 1.1 when Native DSD is unavailable and the DAC supports the matching
   carrier PCM rate and sample container.
3. DSD-to-PCM through Flowery when neither direct DSD path is available.
4. AAudio receives only Flowery-converted PCM; Android's normal PCM mixer is
   never treated as a DSD or DoP transport.

DoP is a bit-preserving DSD carrier, not DSD-to-PCM conversion. Its marker bytes,
carrier sample rate, channel ordering, and USB subslot alignment must remain
validated end to end.

## Current implementation status

- [x] Pin `dsd-pcm` 0.1.0.
- [x] Add streaming DSF/DFF reader dependency `dsd-file` 0.1.0.
- [x] Normalize DSF and DFF chunks through the upstream reader contract.
- [x] Keep DST frames explicitly typed and separate from raw DSD.
- [x] Add regression fixtures for DSF bit-order normalization, DFF byte ordering,
      DST frame identification, and malformed/truncated headers.
- [ ] Integrate DST frame decoding.
- [ ] Route DSF/DFF source chunks into Native DSD and DoP USB output.
- [ ] Route DSD-to-PCM output into USB PCM and AAudio.
- [ ] Integrate seeking, pause/resume, EOF drain, and route-change lifecycle.
- [ ] Run physical DAC verification for Native DSD and DoP.
