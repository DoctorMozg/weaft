# Plugin parity check

Build into a fresh scratch directory and save the build's exit code and combined stdout and stderr.
Use the pinned source and importer inventory to enumerate required components before inspecting the
build output. Include an entry for a selected component even when the importer reports an omission.
The check uses Python's standard library and reads the evidence files as data.

```sh
python3 scripts/check-plugin-parity.py parity.json --report parity-results.json
```

The input holds one run per plugin, target and pinned source revision. This example checks a
custom Claude hook registration, the helper it depends on, and a recorded inert-fixture
discovery observation.

```json
{
  "runs": [{
    "plugin": "demo",
    "target": "claude-code",
    "revision": "fixture-v1",
    "source_root": "input/demo",
    "output_root": "build/claude-code",
    "package_root": "plugins/demo",
    "build_exit": 0,
    "diagnostics": "logs/demo-claude-build.log",
    "blocked_diagnostics": ["WLC019"],
    "required": [{
      "component": "hook-registration",
      "source": ".claude-plugin/plugin.json",
      "destination": "plugins/demo/.claude-plugin/plugin.json",
      "json": [{"pointer": "/hooks", "equals": ["./hooks/custom.json"]}]
    }, {
      "component": "hook-file",
      "source": "hooks/custom.json",
      "destination": "plugins/demo/hooks/custom.json",
      "bytes": true,
      "references": [{
        "base": "plugins/demo",
        "path": "./scripts/helper.sh",
        "destination": "plugins/demo/scripts/helper.sh"
      }],
      "discovery": ["installed-inert"]
    }, {
      "component": "hook-helper",
      "source": "scripts/helper.sh",
      "destination": "plugins/demo/scripts/helper.sh",
      "bytes": true,
      "executable": true
    }],
    "verification": [{
      "scope": "installed-inert",
      "tool": "claude",
      "version": "2.1.352",
      "exit": 0,
      "evidence": "logs/inert-claude-discovery.log",
      "observed": [{
        "component": "hook-file",
        "source": "hooks/custom.json",
        "destination": "plugins/demo/hooks/custom.json"
      }]
    }]
  }],
  "deviations": []
}
```

- Resolve roots and log paths relative to the input JSON, or supply absolute paths. Set
  `output_root` to the host output directory so checks can reach both packages and the
  marketplace index. Set `package_root` to the package directory relative to that host root
  for package-only sizes. It defaults to `.`. Capture per-plugin diagnostic logs for
  per-plugin counts.
- Each required row names an original regular file under `source_root` and an expected regular
  file under `output_root`. A manifest key uses its containing source file. Use `bytes: true`
  for literal byte equality and `executable: true` or `false` for execute permission. Use
  `json` checks for structured registrations and settings. Each compares an RFC 6901 JSON
  pointer to an expected JSON value. A pointer of `""` compares the whole document.
- A reference declares the concrete path extracted from the output, its effective base directory
  relative to `output_root`, and the intended destination relative to `output_root`. For a
  relocated skill, use its emitted directory as the base for skill-local paths. For a
  plugin-root expression, use the emitted package directory. Use `unresolved` with an array
  of descriptions for required dynamic or otherwise unverified references. Each unresolved
  reference fails its row.
- Use `discovery` with the required scope or scopes. The recognized scopes are
  `static-validator` and `installed-inert`. For each claimed observation provide the exact
  component and both paths in a successful verification record, with the pinned host tool
  version and a nonempty local evidence file. The caller records observations from the evidence.
  Keep installed observations tied to inert fixtures and the exact layout they tested. The
  checker reads files and records scope without running a host, installing a package, or
  executing hooks and scripts. Within this checker, a static file or registration check
  establishes packaging evidence. Exact hook producer qualification and vendor submission
  remain separate gates.
- An accepted deviation copies `plugin`, `target`, `revision`, `component`, `source`, and
  `destination` exactly and adds a nonempty `reason`. It records an exception for that
  row's comparison, with the differences still shown. Missing source evidence, a failed
  build, a missing diagnostic log, and selected blocked diagnostics fail independently.

The text summary gives counts, package bytes, diagnostic codes, and up to five affected
rows per run with three differences per row. The JSON report preserves all comparison details
and the recorded verification scope.
Exit 0 means all required rows pass or have an applicable deviation, exit 1 means the comparison
failed, and exit 2 means the input or report could not be processed.

```sh
cargo build --locked -p weaft-cli
python3 scripts/test_check_plugin_parity.py target/debug/weaft
```
