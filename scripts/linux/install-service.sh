#!/usr/bin/env bash
set -euo pipefail

SERVICE_NAME="lucky-draw"
INSTALL_DIR="/opt/lucky-draw"
SERVICE_USER="ld"
SERVICE_FILE="/etc/systemd/system/${SERVICE_NAME}.service"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "${EUID}" -ne 0 ]]; then
  echo "[ERROR] Please run this script with sudo: sudo ./install-service.sh"
  exit 1
fi

if [[ ! -f "${SCRIPT_DIR}/ld-api" ]]; then
  echo "[ERROR] ld-api binary not found in ${SCRIPT_DIR}"
  exit 1
fi

# Determine port from existing or local .env (default 8899)
LD_BIND_VAL="0.0.0.0:8899"
ENV_SOURCE=""
if [[ -f "${INSTALL_DIR}/.env" ]]; then
  ENV_SOURCE="${INSTALL_DIR}/.env"
elif [[ -f "${SCRIPT_DIR}/.env" ]]; then
  ENV_SOURCE="${SCRIPT_DIR}/.env"
fi

if [[ -n "$ENV_SOURCE" ]]; then
  while IFS='=' read -r key value || [[ -n "${key:-}" ]]; do
    [[ -z "${key:-}" || "$key" =~ ^[[:space:]]*# ]] && continue
    if [[ "$key" == "LD_BIND" && -n "$value" ]]; then
      LD_BIND_VAL="$value"
    fi
  done < "$ENV_SOURCE"
fi
APP_PORT="${LD_BIND_VAL##*:}"
[[ -z "$APP_PORT" ]] && APP_PORT="8899"

echo "[1/4] Creating system user and installing files into ${INSTALL_DIR}..."
if ! id -u "${SERVICE_USER}" >/dev/null 2>&1; then
  useradd --system --no-create-home --home-dir "${INSTALL_DIR}" --shell /usr/sbin/nologin "${SERVICE_USER}"
fi

mkdir -p "${INSTALL_DIR}/data"
cp -f "${SCRIPT_DIR}/ld-api" "${INSTALL_DIR}/ld-api"
chmod 755 "${INSTALL_DIR}/ld-api"

if [[ -f "${SCRIPT_DIR}/.env" && ! -f "${INSTALL_DIR}/.env" ]]; then
  cp "${SCRIPT_DIR}/.env" "${INSTALL_DIR}/.env"
  chmod 600 "${INSTALL_DIR}/.env"
fi
if [[ -f "${SCRIPT_DIR}/.env.example" ]]; then
  cp -f "${SCRIPT_DIR}/.env.example" "${INSTALL_DIR}/.env.example"
fi

chown -R "${SERVICE_USER}:${SERVICE_USER}" "${INSTALL_DIR}"

echo "[2/4] Writing systemd unit ${SERVICE_FILE}..."
ENV_FILE_LINE=""
if [[ -f "${INSTALL_DIR}/.env" ]]; then
  ENV_FILE_LINE="EnvironmentFile=${INSTALL_DIR}/.env"
fi

cat > "${SERVICE_FILE}" <<EOF
[Unit]
Description=Lucky Draw Server
After=network.target

[Service]
Type=simple
User=${SERVICE_USER}
Group=${SERVICE_USER}
WorkingDirectory=${INSTALL_DIR}
ExecStart=${INSTALL_DIR}/ld-api
Environment=LD_BIND=${LD_BIND_VAL}
${ENV_FILE_LINE}
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable "${SERVICE_NAME}"
systemctl restart "${SERVICE_NAME}"

echo "[3/4] Opening TCP port ${APP_PORT} if firewall is active..."
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then
  ufw allow "${APP_PORT}/tcp" >/dev/null || echo "[WARN] Could not add ufw rule for ${APP_PORT}/tcp"
elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  firewall-cmd --permanent --add-port="${APP_PORT}/tcp" >/dev/null || true
  firewall-cmd --reload >/dev/null || true
fi

echo "[4/4] Probing health endpoint http://127.0.0.1:${APP_PORT}/health ..."
OK=0
if command -v curl >/dev/null 2>&1; then
  for _ in $(seq 1 20); do
    if curl -sf "http://127.0.0.1:${APP_PORT}/health" >/dev/null; then
      OK=1
      break
    fi
    sleep 0.5
  done
  if [[ "$OK" -eq 1 ]]; then
    echo "[OK] Service ${SERVICE_NAME} is running and healthy."
  else
    echo "[WARN] /health did not respond yet. Check logs: journalctl -u ${SERVICE_NAME} -n 50"
  fi
else
  echo "[INFO] curl not installed; check status with: systemctl status ${SERVICE_NAME}"
fi

echo "Setup URL: http://127.0.0.1:${APP_PORT}/setup"
echo "Logs:      journalctl -u ${SERVICE_NAME} -f"
