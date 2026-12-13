---
status: "accepted"
date: 2026-12-13
deciders: drmozg
---

# Ship compiled host ZIPs and source bundles for runtime builds

<!-- mz-gov:agdr start -->
agdr_id: agdr-adr-0017
timestamp: 2026-12-13T15:14:24+04:00
agent: gov-artifact-writer
model: gpt-6.2-sol
trigger: user-prompt
status: accepted
human_signoff: drmozg@2026-12-13T16:24:38+04:00
<!-- mz-gov:agdr end -->

## Context and Problem Statement

An agent-driven application can ship the skills and configuration it needs with its
executable. Some apps know the host and parameter values at release time. Others need
those inputs at startup or when installing an agent. weaft currently builds host-specific
directory trees from a filesystem source project.

## Decision Drivers

- An app can ship a ready-to-unpack host build or choose its host and parameter values at runtime.
- Both kinds of archive work as standalone files or embedded executable resources.
- Use standard ZIP tooling and the same compiler behavior for release builds and runtime builds.
- Repeated builds are deterministic. Failed builds leave the last usable output in place.

## Considered Options

- Compile host ZIPs during the app release, and support raw source ZIPs with an embedded CLI.
- Ship compiled host ZIPs only.
- Ship source ZIPs and the compiler only.
- Link a reusable weaft compiler library into the application.
- Produce both archives in app release tooling, or use weaft for host ZIPs and
  app tooling for source ZIPs. Both variants use the existing CLI at runtime.

## Decision Outcome

Support both archive workflows in the first release. Apps that know the target and
parameters can ship the finished host tree. Apps that need late binding can embed the
initial source project and the platform-matched weaft CLI, then compile it at runtime.
ZIP lets the app use the same reader for files or embedded bytes and open
members by name. Tar.gz suits sequential extraction and can be smaller for
compressible sources. Stored ZIP keeps reproducibility to a single archive
format and avoids a compressor dependency. [GZIP specification][gzip-spec]

| Archive | Contents | What the app does |
| --- | --- | --- |
| Host ZIP | Final file bytes for one host, relative to that host's output root | Extract and hand the directory to the host |
| Source ZIP | A complete source project rooted at `weaft.yaml`, with original templates and assets | Extract, then invoke the bundled weaft with the selected host and parameters |

### Host ZIP

```sh
weaft build --manifest-path agent-skills --target claude-code --zip
# Writes dist/claude-code.zip
```

- `--zip` requires an explicit host and writes `<out>/<host>.zip`. The default
  build produces a directory. Both paths use the existing compiler and accept
  `--param`. ZIP mode rejects `--plugin` because filtering can omit host indexes,
  and `--sourcemap` because maps are sidecars outside the host tree.
- Include every emitted regular file with its final bytes and host-relative path,
  including dotfiles, configuration, assets and plugin indexes when present.
  Apply exact-path asset overwrites in flat builds and existing collection
  collision rules. A successful empty target produces an empty ZIP.
- Directory publication owns the host directory and source map under `--out`.
  ZIP publication owns only the archive path. ADR-0014 source map invalidation
  applies to directory builds. Lint an extracted host tree with
  `weaft-lint --emitted`. For source attribution, use a mapped directory build.

### Source ZIP and runtime compiler

```sh
weaft bundle-source agent-skills --out dist/agent-skills-source.zip
```

- `bundle-source` takes an explicit, curated source directory containing
  `weaft.yaml` and a destination outside that tree. It archives the directory
  contents as supplied, including plugin manifests, templates, fragments, assets
  and empty directories. The app's release job supplies a source-only directory
  with all local inputs that its project needs. Reject links and special files.
  Validate the source project with the same loader used by `weaft build`.
  Rendering and parameter selection happen when the compiler runs. No host
  wrapper directory or weaft-specific archive metadata is required.
- Pair each source ZIP with the exact compiler builds shipped by the app
  for its supported platforms. Match the packer's weaft version and the
  capabilities required by the source. Collection projects need support in
  the release packer and every paired runtime compiler. On a gated base,
  build both with `unstable-plugin-packages`. Test each paired binary and
  upgrade or roll back the source ZIP and compiler together. The app ships the ZIP and compiler as separate
  resources, whether supplied as files or embedded. Its platform must allow
  staging and launching the executable.
- The reference example uses a standard ZIP reader and Rust `include_bytes!`
  for embedded resources. Stage the project, compiler and output in separate
  app-owned locations. Invoke the compiler by absolute path with
  `weaft build --manifest-path <source> --target <host> --out <staging-output>`
  and any declared `--param` overrides. Prepare the host directory in private
  staging so a successful build that emits zero files yields an empty tree.
  Hand that tree to the host only after a zero exit status. Surface compiler
  diagnostics and discard any incomplete staging output on failure.
  [Rust embedding][include-bytes]

### ZIP and extraction rules

- Use single-volume classic ZIP with Stored entries. Sort UTF-8 member names,
  use forward slashes and fix timestamps, creator platform, attributes and
  optional metadata. Mark UTF-8 names with the ZIP language-encoding flag.
  Check raw logical names before lossy conversion or staging. Reject traversal,
  Windows reserved names and invalid characters, trailing dots or spaces,
  file/directory conflicts, and distinct path components that compare equal
  under Unicode canonical caseless matching (D145). Retain original names.
  Reject entry counts, sizes and offsets at ZIP64 markers or beyond classic
  ZIP limits. Apply these checks at the archive entry points.
  [PKWARE ZIP specification][zip-spec] · [Windows naming][windows-names] ·
  [Unicode D145][unicode-caseless]
- Finalize each ZIP in temporary storage on the destination filesystem, then
  atomically publish it. Build, enumeration, read, validation, write,
  finalization or replacement errors preserve an existing archive.
- Both runtime examples use only archives and compiler binaries supplied
  by the app's own release or installation process. This applies to embedded
  resources and files on disk. Extract into a fresh app-owned staging directory.
  Exact extraction requires the destination to represent paths distinctly.
  Create each logical directory once and each file exclusively to detect
  filesystem-specific aliases. Report extraction errors before handing files
  to the host or starting the compiler. [Create directory][create-dir] ·
  [Create file exclusively][create-new]

### Consequences

- Host ZIPs avoid runtime compilation. Source ZIPs allow runtime configuration
  and add the builder size, an executable launch, and compilation time. Stored
  entries avoid a compression dependency at the cost of archive size. Reassess
  Deflate if representative bundles make size a release issue.
- The staged CLI reuses the complete existing build. An in-process Rust
  integration would require a public build driver shared with the CLI. The
  archive writer must build with the workspace's Rust 1.85 toolchain. Apps
  shipping the compiler must satisfy the applicable redistribution terms.
  [weaft licensing terms](../../LICENSE-COMMERCIAL.md)
- Once published, the two command interfaces, archive roots and classic Stored
  profile are compatibility commitments. Byte-for-byte archive reproducibility
  is scoped to identical inputs and the same weaft release. An incompatible
  format or layout change needs a separate opt-in. Keep the original profile
  selectable and verify an existing reader can still consume it. Apps can
  fall back to ordinary directory builds and their own release tooling.

### Confirmation

- Verify a host ZIP against a clean directory build using an independent ZIP
  reader. Cover a flat project and a collection, a hidden config file, a
  non-ASCII name, a binary asset, a flat asset overwrite and collection
  collision rejection. Check that builds in ZIP mode preserve a mapped
  directory build under the same output root.
- Verify a source ZIP round-trips a curated source tree, including empty
  directories. Build from its extracted contents with two host or parameter
  selections and compare against direct builds of the same source. On each
  advertised runtime platform, run with the actual paired executable and a
  collection fixture. Exercise both runtime examples with file inputs and
  embedded bytes after removing the original source files. Check that the
  all-dropped Antigravity fixture hands off an empty runtime host tree.
- Check archive output on repeat builds and on Linux and Windows for the same
  compiler release. Use the manual release checklist. Check classic ZIP limits
  and reserved markers with synthetic lengths where needed. Verify rejection
  of unsafe or aliased member paths, links in source input, and an output path
  inside the source tree. Verify an unreadable asset subtree prevents archive
  publication. Exercise file and directory aliases during extraction.
- Show that the last good archive survives a Codex hard-byte-budget build error
  and failures during write, finalization or replacement. Verify that a failing
  runtime compilation surfaces diagnostics and leaves the active host tree in place.
- Build with locked dependencies on Rust 1.85 and run directory-build, preview
  and lint CLI tests.

Temporary prototypes checked both paths. A host ZIP reproduced six emitted files
from standalone and embedded bytes. A Linux executable carrying a source ZIP and
the weaft CLI reproduced all ten files of a direct Claude Code collection build.
Production CLI entry points and cross-platform runtime examples remain to be verified.

## Pros and Cons of the Options

### Both workflows with the existing CLI

- Fits release-time and runtime host selection with a common compiler and standard format.
- Adds a second archive contract and makes runtime apps ship a platform-specific executable.

### Compiled host ZIPs only

- Small runtime surface and a simple release package when all inputs are known.
- Runtime parameter changes would need prepared variants or another deployment.

### Source ZIP and compiler only

- Projects remain configurable at runtime with a single source archive.
- Every consumer would ship and run the compiler, even with fixed release inputs.

### App-owned or mixed packaging

- Apps can ZIP a clean host build and a curated source tree today, then ship
  the same pinned CLI. A mixed approach could keep only the host ZIP command
  in weaft and let apps package the source. Both retain compiler parity and
  give apps control over the archive interface.
- Each app would own reproducible metadata, source validation and atomic
  publication for the archives it writes. weaft's two commands share those
  checks and let apps use the same packaging contract for both modes.

### In-process compiler library

- A Rust app could call a library directly and avoid materializing a second executable.
- First needs a public driver for merge, packaging, asset handling and diagnostics
  currently coordinated by the CLI. A memory-only source loader would be a further change.

## More Information

- [ADR-0001, compilation pipeline](0001-weaft-v2-compilation-pipeline-shape.md)
- [ADR-0013, plugin package layout](0013-plugin-packages.md)
- [ADR-0014, source map sidecars](0014-weaft-lint-capability-codex-shadowing-sourcemap-rules.md)

[zip-spec]: https://pkware.cachefly.net/webdocs/APPNOTE/APPNOTE-6.3.8.TXT
[windows-names]: https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file
[unicode-caseless]: https://www.unicode.org/versions/Unicode17.0.0/core-spec/chapter-3/
[include-bytes]: https://doc.rust-lang.org/std/macro.include_bytes.html
[create-dir]: https://doc.rust-lang.org/std/fs/fn.create_dir.html
[create-new]: https://doc.rust-lang.org/std/fs/struct.File.html#method.create_new
[gzip-spec]: https://www.rfc-editor.org/rfc/rfc1952

## Provenance / Links

- **Status** — implementation pending
- **Decision recorded** — 2026-12-13T16:24:38+04:00
- **Human sign-off** — `drmozg@2026-12-13T16:24:38+04:00`
