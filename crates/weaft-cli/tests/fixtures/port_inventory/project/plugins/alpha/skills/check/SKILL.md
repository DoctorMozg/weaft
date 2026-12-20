---
name: check
description: Review changes in Alpha.
---
Review changes on {{ host.id }}.
{% if host_is('codex') %}{{ dispatch('beta:reviewer') }}{% endif %}
Summarize the result.
