# Pinned plugin-root parity fixtures

The four authored Markdown files and the fragment come from the port at
`4c2c86b27a7968af8ea7fef66eab043b53bd6fc9`. The isolated copy of
`mz-base/shared/host-t3.md` adds `when: params.t3` to model physical omission.
The original pinned port renders it empty with the default parameters.

The reference expectations and Claude T3 approval gate come from legacy
v0.84.0 at `8f47844e8a2a459ddc1941a0ab7610e1bb2d9d8a`. The Codex gate comes
from the original Codex renderer at that revision. The Codex references use
the same full expected content with only the legacy renderer's three
plugin-root substitutions and one model spelling substitution in Wave B.
The default gates omit the T3-only aside and delivery paragraph. The Codex
gate keeps the port's generic unavailability wording for its selector.
The T3 host file retains only the matching host's detection paragraph and
uses the bare tool name in Codex. Outer blank lines and trailing spaces
are ignored for the content comparison.

The fixture runs with minimal surviving skills, using the original plugin
names and their real authored documents. It requires no legacy or port
checkout at execution time.
