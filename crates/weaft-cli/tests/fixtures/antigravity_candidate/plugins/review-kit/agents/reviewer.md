---
name: reviewer
description: Review the changes.
main_agent: false
targets:
  antigravity:
    description: Candidate reviewer.
    model: flash
    when:
      fast:
        description: Fast candidate reviewer.
        model: pro
---

Review the changes for {{ host.id }}.
