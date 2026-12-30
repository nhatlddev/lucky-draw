#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

TAR_FILE="./lucky-draw-image.tar"
IMAGE_NAME="lucky-draw:latest"
CONTAINER_NAME="lucky-draw"
VOLUME_NAME="lucky-draw-data"

if ! command -v docker >/dev/null 2>&1; then
  echo "[ERROR] Docker is not installed."
  exit 1
fi

if [[ ! -f "$TAR_FILE" ]]; then
  echo "[ERROR] Image archive not found: $TAR_FILE"
  echo "Run build-linux.bat on your build machine and copy dist/lucky-draw-docker/ here."
  exit 1
fi

LD_PORT="8899"
if [[ -f ".env" ]]; then
  while IFS='=' read -r key value || [[ -n "${key:-}" ]]; do
    [[ -z "${key:-}" || "$key" =~ ^[[:space:]]*# ]] && continue
    if [[ "$key" == "LD_PORT" && -n "$value" ]]; then
      LD_PORT="$value"
    fi
  done < ".env"
fi

echo "[1/3] Loading Docker image from ${TAR_FILE}..."
docker load -i "$TAR_FILE"

echo "[2/3] Starting container ${CONTAINER_NAME} on port ${LD_PORT}..."
docker rm -f "$CONTAINER_NAME" >/dev/null 2>&1 || true

ENV_ARGS=()
if [[ -f ".env" ]]; then
  ENV_ARGS+=(--env-file ".env")
fi

docker run -d \
  --name "$CONTAINER_NAME" \
  --restart unless-stopped \
  -p "${LD_PORT}:8899" \
  -v "${VOLUME_NAME}:/app/data" \
  "${ENV_ARGS[@]}" \
  "$IMAGE_NAME"

echo "[3/3] Probing health endpoint http://127.0.0.1:${LD_PORT}/health ..."
if command -v curl >/dev/null 2>&1; then
  OK=0
  for _ in $(seq 1 20); do
    if curl -sf "http://127.0.0.1:${LD_PORT}/health" >/dev/null; then
      OK=1
      break
    fi
    sleep 0.5
  done
  if [[ "$OK" -eq 1 ]]; then
    echo "[OK] Container ${CONTAINER_NAME} is running and healthy."
  else
    echo "[WARN] /health did not respond yet. Check logs: docker logs -f ${CONTAINER_NAME}"
  fi
fi

echo "Setup URL: http://127.0.0.1:${LD_PORT}/setup"
echo "Logs:      docker logs -f ${CONTAINER_NAME}"
