---
name: triage-ticket
description: Collect symptoms and choose a priority for an incoming support ticket.
targets:
  claude-code:
    allowed_tools: [Read, Grep]
    model: inherit
  cursor:
    globs: ['tickets/**/*.md']
    always_apply: false
---
# Triage a ticket

Work the {{ params.queue }} queue. Start with up to {{ params.max_checks }} checks.

{% include "phases/intake.md" %}

{{ ask("What is affected?", options=["One user", "Multiple users", "Internal staff"], multi=true) }}

{% if host.supports_assets -%}
Use `triage-rubric.txt` to match reported impact to a priority.
{%- else -%}
Apply the team's priority rubric to the reported impact.
{%- endif %}

{% if host.supports.subagent and host.id != "antigravity" -%}
Ask the `ticket-reviewer` subagent to check the summary before recording the priority.
{%- else -%}
Check the summary against the ticket before recording the priority.
{%- endif %}

{% if params.include_followup -%}
Offer a follow-up once the next action has an owner.
{%- endif %}

{% include "fragments/footer.md.j2" %}
