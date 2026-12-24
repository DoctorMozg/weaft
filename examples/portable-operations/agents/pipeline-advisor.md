---
name: pipeline-advisor
description: Advise on a ticket's priority based on reported impact and urgency.
model_tier: inherit
targets:
  supported: [claude-code, codex, antigravity]
---
{{ readonly() }}

{% include "fragments/advisor.md" %}
