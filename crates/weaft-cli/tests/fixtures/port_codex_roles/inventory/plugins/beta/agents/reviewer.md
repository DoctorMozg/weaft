---
name: reviewer
description: Test reviewer prompt.
targets:
  codex:
    description: Direct Beta description.
    model: default-model
    model_reasoning_effort: low
    when:
      deep: {model: selected-model, model_reasoning_effort: high}
      inactive: {description: Inactive Beta description.}
---
Source selection: {{ params.deep }}.
{{ dispatch('gamma:leaf') }}
