# plugin.yaml

`plugins/<name>/plugin.yaml` holds one plugin's metadata and its overrides of the collection's
`weaft.yaml`. It only applies when `weaft.yaml` sets [`plugins_dir`](./weaft-yaml.md#plugins_dir).
For what each host writes from these keys, see [Plugin packages](../plugin-packages.md).

```yaml
description: Review helpers.
version: 1.2.0
author:
  name: Ada
  email: ada@example.com
targets:
  supported: [claude-code, codex]
parameters:
  tone:
    type: string
    default: formal
mcp_servers: {}
```

The file is optional, and an empty file equals no file. The plugin name is the directory name, so
there is no `name` key.

## Unknown keys

Like `weaft.yaml`, this file rejects unknown keys, including inside `targets`, `author` and `marketplace_entry`.
The error lists every accepted key:

```text
invalid plugin.yaml for plugin `plain`
 1 │ name: plain
   · ╰── unknown field `name`, expected one of `description`, `display_name`, `category`, ...
```

Keys that exist only in `weaft.yaml` fail the same way: `name`, `settings`, `ignore`, `plugin`,
`template_imports`, `model_profiles`, `lint`, `marketplace`.

## Merge with the project

A plugin compiles with an effective configuration built from the project's `weaft.yaml` and its own
`plugin.yaml`. Each key follows one rule.

| Key | Rule | Effect |
| --- | --- | --- |
| `targets.supported` | narrow | A nonempty list keeps only the listed hosts, in project order. |
| `parameters` | merge | Merged by name. A redeclared name keeps its type. |
| `mcp_servers` | replace | Present, even as `{}`, replaces the project's servers. |
| `settings`, `ignore`, `plugin` | project only | Cleared for plugins. They stay in `weaft.yaml`. |
| `lint`, `template_imports`, `model_profiles` | inherit | Taken from the project, not settable here. |
| everything else | plugin only | Package metadata, no project counterpart. |

**`targets.supported`** is narrow-only. Absent, `targets: {}` and `supported: []` inherit the
project's hosts. A host the project does not build is an error, even a real one:

```text
plugin `plain`: targets.supported names `pi`, which the project does not support
```

Without `targets.supported` in `weaft.yaml`, the project's hosts are the five defaults.

**`parameters`** adds new names and overlays existing ones. A missing or `null` `default` or
`description` inherits the project value. A different `type` is an error:

```text
plugin `plain`: changes the type of parameter `tone` from string to bool
```

**`mcp_servers`** is all or nothing. With `mcp_servers: {}` the plugin writes no `.mcp.json`. Without
the key it inherits every server.

## Keys

| Key | Type | Notes |
| --- | --- | --- |
| `description` | string | Required by Codex. Also `{{ plugin.description }}`. |
| `version` | string | Semver `MAJOR.MINOR.PATCH`. Required by Codex. Also `{{ plugin.version }}`. |
| `display_name` | string | Nonblank. Listing name in the Claude Code and Codex manifests. |
| `category` | string | Nonblank. Claude Code marketplace entry. Codex uses `targets.codex.interface.category`. |
| `author` | map | `name` required, `email` and `url` optional. Codex requires a nonblank `name`. |
| `homepage`, `repository` | string | Must start with a URI scheme. |
| `license` | string | License identifier. |
| `keywords` | list of strings | Omitted from the manifest when empty. |
| `documentation_url`, `support_url` | string | `https://` URL. Claude Code manifest. |
| `privacy_policy_url`, `terms_of_service_url` | string | `https://` URL. Claude Code and Codex manifests. |
| `dependencies` | list of strings | `name` or `name@marketplace`, kebab-case, no duplicates. Claude Code only. |
| `marketplace_entry` | map | Claude Code marketplace listing overrides. |
| `targets` | map | `supported`, `claude-code` and `codex`. |
| `native_hooks` | map | [Native hook registrations](../plugin-packages.md#hook-packages) by target. |
| `package_files` | list | [Literal files and executable modes](../plugin-packages.md#declared-package-files) by target. |
| `literal_markdown` | list of strings | Plugin-relative paths to Markdown artifacts and companions whose content is literal. The importer sets this for upstream Markdown. |
| `parameters` | map | Same shape as in [`weaft.yaml`](./weaft-yaml.md#parameters). |
| `mcp_servers` | map | Same shape as in [`weaft.yaml`](./weaft-yaml.md#mcp_servers). |
| `user_config` | map | [Typed runtime options](../plugin-packages.md#runtime-options) for Claude Code. |

### `targets.claude-code.types`

A package-relative `.d.ts` path for a Claude plugin's type contract. The file must
be a `package_files` entry for `claude-code`. The generated manifest writes it
with a leading `./`.

### `targets.codex.mcp_servers`

This boolean defaults to false. Set it to true to include servers declared in this
`plugin.yaml` in the Codex package. See the [supported shapes](../plugin-packages.md#codex-package-mcp).

### `targets.codex.interface`

Codex listing fields, all optional: `short_description`, `long_description`, `developer_name`,
`category`, `website_url` (`https://`), `brand_color` (`"#RRGGBB"`, quoted), `capabilities` (list) and
`default_prompt` (list of at most three, 1 to 512 characters each). Set `logo` and `composer_icon`
to paths relative to the Codex package root. Each path must name a packaged PNG, JPEG, WebP or
SVG file. The manifest writes these paths with a leading `./`.

```yaml
targets:
  codex:
    interface:
      category: Developer Tools
      brand_color: "#7a2bFC"
      default_prompt: ["Review the current change."]
      logo: ./references/logo.svg
      composer_icon: ./references/composer.svg
```

## What is checked, and when

Wrong types and unknown keys fail when the project loads. Values are checked when a host writes a
package.

| Problem | Result |
| --- | --- |
| Unknown key, wrong type, `author` without `name`, `keywords: x` | Load error, nothing builds. |
| Invalid or duplicate `dependencies` entry | Load error. |
| Plugin directory name not kebab-case, or starting with `claude-` or `anthropic-` | Load error. |
| `targets.supported` names a host the project lacks | Load error. |
| A parameter changes type | Load error. |
| A runtime option has an invalid definition | Load error. |
| An opted-in Codex MCP server has unsupported fields or values | [WLP006](../rules/wlp006.md), withholds Codex. |
| Codex package missing `version`, `description` or `author` | [WLP005](../rules/wlp005.md), withholds that host. |
| Bad `version`, URL, `display_name`, `brand_color` or more than three `default_prompt` | [WLP006](../rules/wlp006.md), withholds that host. |
| Metadata a host cannot represent | [WLP023](../rules/wlp023.md) warning. |
| Directory under `plugins_dir` with no `plugin.yaml` and no kind folder | [WLP009](../rules/wlp009.md) warning, skipped. |

A plugin with an empty `plugin.yaml` still builds on Claude Code and Cursor. It fails Codex with three
[WLP005](../rules/wlp005.md) errors until `description`, `version` and `author` are set, and the other
hosts still write.

## Marketplace keys

The marketplace index comes from [`marketplace`](./weaft-yaml.md#marketplace) in `weaft.yaml`, with one
entry per plugin. Claude Code listings use the top-level description, version and category when
authored. Set `marketplace_entry` to override listing values independently of the package manifest.

```yaml
description: Review helpers.
marketplace_entry:
  description: Review changes and summarize findings.
  keywords: [code review]
  tags: [developer tools]
  strict: false
```

The block accepts `description`, `display_name`, `category`, `author`, `homepage`, `repository`,
`license`, `keywords`, `tags`, `strict` and `default_enabled`. All fields are optional. An empty list
is emitted as authored. The compiler generates the entry name and source path and uses the package
version. Components stay in the package, so `strict: false` is valid for the generated listing
even when the package has skills, agents, commands or hooks.

A `dependencies` entry without a marketplace resolves in the plugin's own marketplace.
Codex takes its listing category from `targets.codex.interface.category`.
