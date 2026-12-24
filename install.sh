#!/usr/bin/env bash
set -euo pipefail

[ -n "${BASH_VERSION:-}" ] || { echo "error: install.sh requires bash, not sh"; exit 1; }

REPO="DoctorMozg/weaft"
# Each archive holds both executables. The naming must match release.yml: weaft-$tag-$target.
BINARIES=(weaft weaft-lint)
DEFAULT_INSTALL_DIR="${CARGO_HOME:-$HOME/.cargo}/bin"

SUPPORTED_TARGETS="x86_64/aarch64-unknown-linux-musl, x86_64/aarch64-apple-darwin, x86_64/aarch64-pc-windows-msvc"

unsupported() {
  echo "error: unsupported platform: $1. Supported targets: ${SUPPORTED_TARGETS}" >&2
  exit 1
}

detect_target() {
  local os arch cpu
  os=$(uname -s)
  arch=$(uname -m)
  case "$arch" in
    x86_64|amd64) cpu=x86_64 ;;
    aarch64|arm64) cpu=aarch64 ;;
    *) unsupported "$os/$arch" ;;
  esac

  case "$os" in
    # The static musl builds run on glibc and musl distributions alike.
    Linux) echo "${cpu}-unknown-linux-musl" ;;
    Darwin) echo "${cpu}-apple-darwin" ;;
    MINGW*|MSYS*|CYGWIN*)
      echo "note: detected Windows shell ($os); installation works under Git Bash" >&2
      echo "${cpu}-pc-windows-msvc"
      ;;
    *) unsupported "$os/$arch" ;;
  esac
}

fetch() {
  local url="$1" dest="$2"
  if command -v curl >/dev/null 2>&1; then
    curl --proto '=https' --tlsv1.2 --retry 5 -fsSL -o "$dest" "$url"
  elif command -v wget >/dev/null 2>&1; then
    wget --secure-protocol=TLSv1_2 -qO "$dest" "$url"
  else
    echo "error: neither curl nor wget found; one is required" >&2
    exit 1
  fi
}

# A poisoned API response or env var must not smuggle shell metacharacters or
# path segments into the download URL.
validate_version() {
  if ! echo "$1" | grep -qE '^v[0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$'; then
    echo "error: unexpected version format from $2: $1" >&2
    exit 1
  fi
}

latest_version() {
  local response tag
  response=$(mktemp)
  if ! fetch "https://api.github.com/repos/${REPO}/releases/latest" "$response" 2>/dev/null; then
    : > "$response"
  fi
  tag=$(grep '"tag_name"' "$response" | sed 's/.*"tag_name": *"\(.*\)".*/\1/' | head -1)
  rm -f "$response"
  if [ -z "$tag" ]; then
    echo "error: no release found for ${REPO}; install with cargo instead: cargo install weaft-cli weaft-lint" >&2
    exit 1
  fi
  validate_version "$tag" "GitHub API"
  echo "$tag"
}

verify_archive() {
  local archive="$1" sha_url="$2"
  if [ "${WEAFT_SKIP_SHA256:-0}" = "1" ]; then
    echo "warning: sha256 verification skipped (WEAFT_SKIP_SHA256=1)" >&2
    return 0
  fi

  local sha_file="${archive}.sha256"
  fetch "$sha_url" "$sha_file" || { echo "error: failed to download checksum from $sha_url" >&2; exit 1; }

  local expected actual
  expected=$(awk '{print $1}' "$sha_file")
  [ -n "$expected" ] || { echo "error: checksum file is empty: $sha_file" >&2; exit 1; }
  if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$archive" | awk '{print $1}')
  elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 "$archive" | awk '{print $1}')
  else
    echo "error: neither sha256sum nor shasum found; cannot verify archive" >&2
    exit 1
  fi
  if [ "$actual" != "$expected" ]; then
    echo "error: sha256 mismatch for $archive (expected $expected, got $actual)" >&2
    exit 1
  fi
  echo "sha256 verified: $(basename "$archive")"
}

extract_archive() {
  local archive="$1" scratch_dir="$2"
  case "$archive" in
    *.tar.gz) tar -xzf "$archive" -C "$scratch_dir" ;;
    *.zip)
      # Git Bash may lack unzip and its GNU tar can't read ZIP, but Windows' own tar.exe can.
      "$(cygpath -u "$SYSTEMROOT")/System32/tar.exe" -xf "$(cygpath -w "$archive")" \
        -C "$(cygpath -w "$scratch_dir")"
      ;;
  esac
  # A planted symlink could redirect the install below to an attacker-chosen path.
  find "$scratch_dir" -type l -delete
}

install_binaries() {
  local scratch_dir="$1" install_dir="$2" name path
  mkdir -p "$install_dir"
  for name in "${BINARIES[@]}"; do
    path=$(find -P "$scratch_dir" -maxdepth 1 -type f \( -name "$name" -o -name "$name.exe" \) | head -1)
    if [ -z "$path" ]; then
      echo "error: $name not found in the extracted archive" >&2
      exit 1
    fi
    case "$path" in
      *.exe) mv "$path" "$install_dir/" ;;
      *) mv "$path" "$install_dir/" && chmod +x "$install_dir/$name" ;;
    esac
    echo "Installed $name to $install_dir"
  done
}

main() {
  local install_dir version target ext base scratch_dir url_base

  install_dir="${WEAFT_INSTALL_DIR:-$DEFAULT_INSTALL_DIR}"
  version="${WEAFT_VERSION:-}"
  if [ -n "$version" ]; then
    validate_version "$version" "WEAFT_VERSION"
  else
    version=$(latest_version)
  fi
  target=$(detect_target)

  scratch_dir=$(mktemp -d)
  # Expand now: the local is out of scope by the time EXIT fires under `set -u`.
  # shellcheck disable=SC2064
  trap "rm -rf '$scratch_dir'" EXIT

  ext="tar.gz"
  case "$target" in
    *windows-msvc) ext="zip" ;;
  esac
  base="weaft-${version}-${target}"
  url_base="https://github.com/${REPO}/releases/download/${version}"

  echo "Installing weaft ${version} (${target})..."
  fetch "${url_base}/${base}.${ext}" "$scratch_dir/${base}.${ext}" \
    || { echo "error: could not download ${url_base}/${base}.${ext}" >&2; exit 1; }
  # The upload action names the sidecar after the archive base, without its extension.
  verify_archive "$scratch_dir/${base}.${ext}" "${url_base}/${base}.sha256"
  extract_archive "$scratch_dir/${base}.${ext}" "$scratch_dir"
  install_binaries "$scratch_dir" "$install_dir"

  case ":$PATH:" in
    *":${install_dir}:"*) ;;
    *) echo "note: add '${install_dir}' to your PATH to use weaft from any shell" ;;
  esac
}

main "$@"
