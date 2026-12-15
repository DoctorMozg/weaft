---
name: triage-ticket
description: Assess a support ticket's impact and agree on a priority.
---
{% from "weaft/ops.j2" import available, choose, delegate, discover_tool, require_approval, task_create, task_done, task_start %}
{% set task = "Triage the support ticket" %}
{% set assessment = "Check the proposed priority against the reported impact." %}

# Triage a ticket

{{ task_create(task, "Record the affected users, impact, urgency, and suggested priority.") }}
{{ task_start(task) }}

{{ choose("Who is affected?", ["One user", "Multiple users", "Internal staff"], multi=true) }}

Ask what stopped working, when it began, and whether a workaround is available.
Draft a short summary and propose a priority.

{% call require_approval("Continue with the priority assessment?") %}
{% if params.t3 and available("subagent", "pipeline-advisor") -%}
{{ discover_tool("T3 delegate_task") }}
Stop if the launcher is unavailable or cannot run a fresh read-only task and return a complete result.
Use the verified launcher to run the following task. Pass only the ticket summary and proposed priority as context.

{% include "fragments/advisor.md" %}
Use the completed advisory result in the triage summary. If the result is missing or partial, stop.
{%- else -%}
{{ delegate("pipeline-advisor", assessment, fallback="inline") }}
{%- endif %}
{% endcall %}

Report the affected users, agreed priority, and next action.
{{ task_done(task) }}
