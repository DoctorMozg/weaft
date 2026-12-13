# Use weaft ZIPs at runtime

This standalone Rust example extracts a compiled host ZIP or builds a source ZIP with
the weaft executable supplied by the app. It uses the same seekable ZIP reader for disk
files and embedded resources. Supply archives and executables from your release or
installation process. The example expects weaft's Stored ZIP format.

## Run from files

From the repository root, use an existing absolute scratch directory in place of `$RUN`.
The examples use shell syntax for Linux and macOS. On Windows, use the native `.exe`
binaries. `APP_DIR` must be an existing directory with access restricted to the app.
Windows staging directories inherit its access controls.

```sh
mkdir "$RUN/app"
cargo build --locked --release -p weaft-cli --target-dir "$RUN/compiler"
cargo build --locked --release --manifest-path examples/zip-runtime/Cargo.toml \
  --target-dir "$RUN/runtime-file"

WEAFT="$RUN/compiler/release/weaft"
RUNTIME="$RUN/runtime-file/release/weaft-zip-runtime"
"$WEAFT" build --manifest-path examples/quickstart --target claude-code --zip \
  --out "$RUN" --param reviewer_focus=security
"$WEAFT" bundle-source examples/quickstart --out "$RUN/source.zip"

"$RUNTIME" host "$RUN/claude-code.zip" "$RUN/app"
"$RUNTIME" source "$RUN/source.zip" "$WEAFT" claude-code "$RUN/app" \
  --param reviewer_focus=security
```

Each successful invocation prints the absolute path of a new host directory. Pass that path
to the agent host. When finished, remove the returned directory in host mode, or its parent
directory in source mode. Source mode keeps the source, executable and output in separate
temporary directories. It runs the staged executable by absolute path and removes both the
source and the executable after the build. The runtime writes its diagnostics and the
compiler's output to stderr. A failure exits with status 1 without handing off a directory.
A successful build with no emitted files hands off an empty directory.

## Embed the resources

Build with `embedded` and point the three environment variables at absolute file paths
for `include_bytes!`. Use the compiler executable built for the runtime's platform. It
must match the release that packed the source archive. The runtime platform must allow launching an executable
from `APP_DIR`. Redistribution is subject to the [weaft licensing terms](../../LICENSE-COMMERCIAL.md).

```sh
export WEAFT_HOST_ZIP="$RUN/claude-code.zip"
export WEAFT_SOURCE_ZIP="$RUN/source.zip"
export WEAFT_COMPILER="$WEAFT"
cargo build --locked --release --manifest-path examples/zip-runtime/Cargo.toml \
  --features embedded --target-dir "$RUN/runtime-embedded"

EMBEDDED="$RUN/runtime-embedded/release/weaft-zip-runtime"
"$EMBEDDED" embedded-host "$RUN/app"
"$EMBEDDED" embedded-source claude-code "$RUN/app" --param reviewer_focus=security
```

After building the embedded runtime, it can run those commands with all three resource
files removed. See the [release checklist](../../docs/release-checklist.md) for the
native verification steps.
