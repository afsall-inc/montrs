# montrs-image-core

Validated, serializable image request specs.

An `ImageSpec` describes what an image *should* be — source path, target
dimensions, quality, format — without touching the filesystem or an encoder.
That keeps request parsing (query strings, `montrs.toml`, API payloads) cheap
and testable, and lets the optimizer reject bad input before doing any work.

## Validation

- `ImageSpec::new(source)` defaults to original format, quality 80, no resize.
- `validate(max_dimension)` rejects quality outside 1–100, zero dimensions, and
  dimensions above the configured maximum.
- `resolve_under(root)` resolves the source and refuses paths that escape
  `root` (no `../` traversal).
- `cache_key()` is a stable string derived from every field, used for cache
  filenames.

`ImageSpec` and `ImageFormat` are `serde` types, so a spec can travel over the
wire unchanged.
