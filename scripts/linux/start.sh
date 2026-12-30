#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

if [[ -f ".env" ]]; then
  set -a
  # shellcheck disable=SC1091
  while IFS='=' read -r key value || [[ -n "${key:-}" ]]; do
    [[ -z "${key:-}" || "$key" =~ ^[[:space:]]*# ]] && continue
    key="${key#"${key%%[![:space:]]*}"}"
    key="${key%"${key##*[![:space:]]}"}"
    export "$key=$value"
  done < ".env"
  set +a
fi

export LD_BIND="${LD_BIND:-0.0.0.0:8899}"
APP_PORT="${LD_BIND##*:}"
[[ -z "$APP_PORT" ]] && APP_PORT="8899"

if [[ ! -f "./ld-api" ]]; then
  echo "[ERROR] ./ld-api not found in $SCRIPT_DIR"
  echo "Run build-linux.bat on your build machine and copy dist/lucky-draw-linux/ here."
  exit 1
fi

chmod +x ./ld-api
mkdir -p ./data

echo "================================================================"
echo "  LUCKY DRAW SERVER (LINUX)"
echo "================================================================"
echo "  Executable : $SCRIPT_DIR/ld-api"
echo "  LD_BIND    : $LD_BIND"
echo "  Local URL  : http://127.0.0.1:${APP_PORT}"
if command -v hostname >/dev/null 2>&1; then
  for ip in $(hostname -I 2>/dev/null || true); do
    [[ "$ip" == *:* ]] && continue
    echo "  LAN URL    : http://${ip}:${APP_PORT}"
  done
fi
echo "  Press Ctrl+C to stop the server."
echo "================================================================"

exec ./ld-api
