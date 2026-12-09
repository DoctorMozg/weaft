#!/usr/bin/env bash
# Renders the README hero banner from hero.html in both themes -> ../weaft-paper.webp, ../weaft-enamel.webp
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
for theme in paper enamel; do
  google-chrome --headless=new --disable-gpu --hide-scrollbars --allow-file-access-from-files \
    --force-device-scale-factor=2 --virtual-time-budget=4000 --window-size=1280,440 \
    --screenshot="$tmp/$theme.png" "file://$here/hero.html?theme=$theme" 2>/dev/null
  ffmpeg -v error -y -i "$tmp/$theme.png" -vf scale=1440:-1:flags=lanczos -c:v libwebp -quality 92 "$here/../weaft-$theme.webp"
  echo "rendered $here/../weaft-$theme.webp"
done
