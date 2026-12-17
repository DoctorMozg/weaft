#!/usr/bin/env bash
# Refresh or check the Codex reasoning-effort catalog evidence (ADR-0039 determination 6).
#
# For every stable openai/codex tag from the floor to the pin, resolve the tag object and its
# commit with `git ls-remote`, resolve the catalog blob in that commit's tree, fetch the raw
# catalog and check its git blob ID, then record its sha256 and per-model effort lists.
# Both modes require every recorded tag in range and refuse tag, commit, blob or sha256 drift.
#
#   scripts/codex-effort-catalog.sh check   regenerate and diff against the committed fixture
#   scripts/codex-effort-catalog.sh write   replace the committed fixture
#
# Needs the network, bash, git, curl, jq and sha256sum (or shasum).
set -euo pipefail

readonly REPO=https://github.com/openai/codex
readonly RAW=https://raw.githubusercontent.com/openai/codex
readonly CATALOG=codex-rs/models-manager/models.json
readonly SCHEMA=codex-rs/core/config.schema.json
readonly FLOOR=0.173.0
readonly PIN=0.177.4

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
readonly FIXTURE=$root/crates/weaft-cli/tests/fixtures/port_agent_fields/codex-effort-catalogs.json

usage() {
    echo "usage: $0 check|write" >&2
    exit 2
}

[[ $# -eq 1 ]] || usage
mode=$1
[[ $mode == check || $mode == write ]] || usage

sha256() {
    if command -v sha256sum >/dev/null; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

# True when version $1 <= version $2.
version_le() {
    [[ $(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n1) == "$1" ]]
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [[ -f $FIXTURE ]]; then
    cp "$FIXTURE" "$work/recorded.json"
else
    echo '{"tags": [], "catalogs": {}}' >"$work/recorded.json"
fi

# Fail when upstream changed an identity the fixture records at the jq path $2.
expect_recorded() {
    local label=$1 path=$2 observed=$3 recorded
    recorded=$(jq -r "$path // empty" "$work/recorded.json")
    [[ -z $recorded || $recorded == "$observed" ]] || {
        echo "$label: upstream $observed differs from recorded $recorded" >&2
        exit 1
    }
}

git ls-remote --tags "$REPO" 'refs/tags/rust-v*' >"$work/refs"

# Stable tags only, in version order, from the floor to the pin.
tags=()
while read -r version; do
    if version_le "$FLOOR" "$version" && version_le "$version" "$PIN"; then
        tags+=("rust-v$version")
    fi
done < <(awk -F'\t' '$2 ~ /^refs\/tags\/rust-v[0-9]+\.[0-9]+\.[0-9]+$/ { sub("refs/tags/rust-v", "", $2); print $2 }' "$work/refs" | sort -V)
[[ ${#tags[@]} -gt 0 ]] || { echo "no stable tags between $FLOOR and $PIN" >&2; exit 1; }
[[ ${tags[0]} == "rust-v$FLOOR" ]] || { echo "floor tag rust-v$FLOOR not found" >&2; exit 1; }
[[ ${tags[${#tags[@]} - 1]} == "rust-v$PIN" ]] || { echo "pin tag rust-v$PIN not found" >&2; exit 1; }

jq -r '.tags[].tag' "$work/recorded.json" >"$work/recorded-tags"
while IFS= read -r tag; do
    version=${tag#rust-v}
    if version_le "$FLOOR" "$version" && version_le "$version" "$PIN" &&
        ! awk -v ref="refs/tags/$tag" '$2 == ref { found = 1; exit } END { exit !found }' "$work/refs"; then
        echo "$tag: recorded release missing upstream" >&2
        exit 1
    fi
done <"$work/recorded-tags"

git init -q --bare "$work/repo"
fetch=()
for tag in "${tags[@]}"; do
    fetch+=("refs/tags/$tag:refs/tags/$tag")
done
# Trees only: the blob IDs come from each commit's tree, the bytes from the raw download.
git -C "$work/repo" fetch -q --depth=1 --filter=blob:none "$REPO" "${fetch[@]}"

echo '[]' >"$work/tags.json"
echo '{}' >"$work/catalogs.json"
for tag in "${tags[@]}"; do
    object=$(awk -v ref="refs/tags/$tag" '$2 == ref { print $1 }' "$work/refs")
    peeled=$(awk -v ref="refs/tags/$tag^{}" '$2 == ref { print $1 }' "$work/refs")
    commit=${peeled:-$object}
    fetched=$(git -C "$work/repo" rev-parse "refs/tags/$tag^{commit}")
    [[ $fetched == "$commit" ]] || {
        echo "$tag: fetched commit $fetched differs from ls-remote $commit" >&2
        exit 1
    }
    fetched_object=$(git -C "$work/repo" rev-parse "refs/tags/$tag")
    [[ $fetched_object == "$object" ]] || {
        echo "$tag: fetched tag object $fetched_object differs from ls-remote $object" >&2
        exit 1
    }
    blob=$(git -C "$work/repo" rev-parse "$commit:$CATALOG")
    record=".tags[] | select(.tag == \"$tag\")"
    expect_recorded "$tag tag object" "$record | .tag_object" "$object"
    expect_recorded "$tag commit" "$record | .commit" "$commit"
    expect_recorded "$tag catalog blob" "$record | .catalog_blob" "$blob"

    if [[ $(jq --arg blob "$blob" 'has($blob)' "$work/catalogs.json") == false ]]; then
        curl -fsSL --retry 3 -o "$work/$blob.json" "$RAW/$commit/$CATALOG"
        hashed=$(git hash-object "$work/$blob.json")
        [[ $hashed == "$blob" ]] || {
            echo "$tag: downloaded catalog hashes to $hashed, tree has $blob" >&2
            exit 1
        }
        digest=$(sha256 "$work/$blob.json")
        expect_recorded "$tag catalog $blob sha256" ".catalogs[\"$blob\"].sha256" "$digest"
        jq -e '[.models[].slug] | length == (unique | length)' "$work/$blob.json" >/dev/null || {
            echo "$tag: catalog $blob repeats a model slug" >&2
            exit 1
        }
        jq --arg blob "$blob" --arg sha256 "$digest" --slurpfile catalog "$work/$blob.json" \
            '.[$blob] = {
                sha256: $sha256,
                models: ($catalog[0].models
                    | map({key: .slug, value: [.supported_reasoning_levels[].effort]})
                    | from_entries)
            }' "$work/catalogs.json" >"$work/next.json"
        mv "$work/next.json" "$work/catalogs.json"
        echo "$tag: catalog $blob sha256 $digest" >&2
    else
        echo "$tag: catalog $blob (already verified)" >&2
    fi

    curl -fsSL --retry 3 -o "$work/schema.json" "$RAW/$commit/$SCHEMA"
    jq --arg tag "$tag" --arg object "$object" --arg commit "$commit" --arg blob "$blob" \
        --slurpfile schema "$work/schema.json" \
        '. += [{
            tag: $tag,
            tag_object: $object,
            commit: $commit,
            catalog_blob: $blob,
            schema_reasoning_effort: $schema[0].definitions.ReasoningEffort
        }]' "$work/tags.json" >"$work/next.json"
    mv "$work/next.json" "$work/tags.json"
done

jq -n -S --arg repo "$REPO" --arg catalog "$CATALOG" --arg schema "$SCHEMA" \
    --arg floor "rust-v$FLOOR" --arg pin "rust-v$PIN" \
    --slurpfile tags "$work/tags.json" --slurpfile catalogs "$work/catalogs.json" \
    '{
        repository: $repo,
        catalog_path: $catalog,
        schema_path: $schema,
        floor: $floor,
        pin: $pin,
        tags: $tags[0],
        catalogs: $catalogs[0]
    }' >"$work/fixture.json"

if [[ $mode == write ]]; then
    cp "$work/fixture.json" "$FIXTURE"
    echo "wrote ${FIXTURE#"$root"/}" >&2
elif diff -u "$FIXTURE" "$work/fixture.json"; then
    echo "${FIXTURE#"$root"/} matches upstream for ${#tags[@]} tags" >&2
else
    echo "${FIXTURE#"$root"/} differs from upstream" >&2
    exit 1
fi
