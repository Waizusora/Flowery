# WavPack upstream source

Flowery vendors the official WavPack C library directly from the upstream
`dbry/WavPack` repository.

- Upstream release: `5.9.0`
- Upstream commit: `5803634a030e2a11dba602ba057b89cc34486c67`
- Upstream repository: https://github.com/dbry/WavPack
- License: BSD-3-Clause; see [COPYING](COPYING).

The native Rust decoder calls the C API through direct `extern "C"` FFI.
No Rust WavPack wrapper crate is used. The vendored upstream revision is
selected and upgraded by Flowery maintainers; it is not selected by a wrapper.

## Flowery integration scope

The initial decoder supports standalone lossless WavPack files (`.wv`) using the
64-bit callback API. Hybrid files requiring a separate `.wvc` correction file
are rejected explicitly; WavPack DSD streams are not part of this initial PCM
playback integration.

Flowery carries one portability-only source adjustment in `src/tag_utils.c`:
include `<strings.h>` on non-Windows targets so the POSIX `strcasecmp`
declaration is explicit when the upstream C code is compiled in strict C99 mode.
