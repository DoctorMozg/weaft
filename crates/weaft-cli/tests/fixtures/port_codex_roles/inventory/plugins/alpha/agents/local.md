---
name: local
description: Test local prompt.
---
Caller selection: {{ params.deep }}.
{{ dispatch('beta:reviewer') }}
