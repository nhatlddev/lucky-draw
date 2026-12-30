#!/usr/bin/env bash
set -euo pipefail

SERVICE_NAME="lucky-draw"
INSTALL_DIR="/opt/lucky-draw"
SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"

if [[ "${EUID}" -ne 0 ]]; then
  echo "[ERROR] Please run this script with sudo: sudo ./uninstall-service.sh"
  exit 1
fi

echo "Stopping and removing ${SERVICE_NAME}.service..."
systemctl stop "${SERVICE_NAME}" 2>/dev/null || true
systemctl disable "${SERVICE_NAME}" 2>/dev/null || true
rm -f "${SERVICE_FILE}"
systemctl daemon-reload

if [[ -f "${INSTALL_DIR}/ld-api" ]]; then
  rm -f "${INSTALL_DIR}/ld-api"
fi

echo "[OK] Service and binary removed. ${INSTALL_DIR}/data was kept intact."
