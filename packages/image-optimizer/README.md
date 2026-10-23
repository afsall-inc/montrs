# montrs-image-optimizer

Bounded server-side image optimization policy.

Applies an `OptimizerConfig` to an `ImageSpec` from `montrs-image-core`: the
source must resolve under the configured root, exist, and stay inside the size
and dimension budgets. Requests that fail are rejected with a typed
`OptimizerError` instead of being processed.

## Policy fields

- `root` — directory sources must resolve inside.
- `max_dimension` — largest allowed width/height.
- `max_file_size` — largest source file accepted.

## API

- `validate_spec(&spec)` — checks the spec and returns the resolved source path.
- `cache_path(&spec, cache_root)` — deterministic output path derived from
  `ImageSpec::cache_key()`.

Keeping the policy in one struct means SSR handlers, the CLI, and tests all
enforce the same limits.
