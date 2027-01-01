# montrs-film

Deterministic film layer for MontRS, written in 100% pure Rust (no C/C++ FFI,
no vendored third-party source, no GPU, no threads).

## Modules

| Module | Contents |
|--------|----------|
| `timeline` | exact-nanosecond `Nanos` time, frame/timecode conversion, keyframes and interpolation, beats/markers, takes, reels and edit decisions |
| `edit` | non-linear editing: `EditTrack`, `EditClip`, insert/overwrite/trim/slip/roll/ripple/razor operations, undo/redo history |
| `grade` | colour grade parameters, transfer functions, LUT-style lookups, CDL-style lift/gamma/gain, saturation, contrast and curves |
| `qa` | deterministic render QA: PSNR/SSIM-style metrics, histogram comparison, banding, clipping, temporal flicker and frozen-frame checks |
| `codec` | frame header/sequence encoding with checksums, raw/RLE container round-trip, timebase validation |
| `audio` | sample buffers, deterministic mixing with per-clip gain/fades/pan, reverb, WAV read/write, onset/beat/pitch/loudness analysis |
| `character` | canonical 22-joint humanoid rig, forward kinematics, BVH import/export, retargeting, two-bone IK, foot planting, monocular landmark solve, visemes |

## Determinism

Everything is a pure function of exact nanosecond time (`montrs_math::Nanos`)
and the project document. There are no wall-clock reads, no unseeded random
draws and no hash-map iteration orders; seeded noise uses
`montrs_math::Pcg32`. Degenerate input returns a typed error
(`CharacterError`, `EditError`, `AudioError`, `CodecError`, ...) rather than
panicking.

## Verification

```bash
cargo fmt -p montrs-film
cargo clippy -p montrs-film --all-targets -- -D warnings
cargo test -p montrs-film
```

## License

Apache-2.0 OR MIT.
