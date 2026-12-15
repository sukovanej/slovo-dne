#!/usr/bin/env bash
# Uploads the cross-compiled binary and the production env file, then restarts the service.
# Run through `mise run deploy`, which builds first and loads secrets from .env.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${DEPLOY_HOST:?Set DEPLOY_HOST in .env, e.g. DEPLOY_HOST=root@203.0.113.7}"
: "${DOMAIN:?DOMAIN missing}"
missing=()
for v in GEMINI_API_KEY GROQ_API_KEY BOB_EMAIL ALICE_EMAIL GOOGLE_CLIENT_ID GOOGLE_CLIENT_SECRET; do
  [ -n "${!v:-}" ] || missing+=("$v")
done
if [ ${#missing[@]} -gt 0 ]; then
  echo "Missing in .env: ${missing[*]}" >&2
  exit 1
fi

BIN=server/target/x86_64-unknown-linux-musl/release/slovo-dne
[ -f "$BIN" ] || { echo "Binary not found, run: mise run build:release" >&2; exit 1; }

envfile=$(mktemp)
trap 'rm -f "$envfile"' EXIT
cat > "$envfile" <<ENV
BIND=127.0.0.1:3000
PUBLIC_URL=https://${DOMAIN}
DATA_DIR=/var/lib/slovo
RUST_LOG=slovo_dne=info,tower_http=info
DEV_LOGIN=0
START_DATE=${START_DATE:-}
ALLOWED_USERS="${BOB_EMAIL}:de:Bob,${ALICE_EMAIL}:es:Alice"
GOOGLE_CLIENT_ID="${GOOGLE_CLIENT_ID}"
GOOGLE_CLIENT_SECRET="${GOOGLE_CLIENT_SECRET}"
IMAGE_BACKEND=codex
CODEX_BIN=/usr/local/bin/codex
CODEX_HOME=/var/lib/slovo/.codex
# Gemini writes the best Czech; Groq answers when Gemini is down.
AI_BACKEND=gemini,groq
GEMINI_API_KEY="${GEMINI_API_KEY}"
GROQ_API_KEY="${GROQ_API_KEY}"
ENV

echo "==> Uploading to ${DEPLOY_HOST}"
scp -q "$BIN" "${DEPLOY_HOST}:/opt/slovo/slovo-dne.new"
scp -q "$envfile" "${DEPLOY_HOST}:/etc/slovo/env.new"
ssh "$DEPLOY_HOST" 'set -e
  install -m 600 /etc/slovo/env.new /etc/slovo/env && rm /etc/slovo/env.new
  chmod 755 /opt/slovo/slovo-dne.new && mv /opt/slovo/slovo-dne.new /opt/slovo/slovo-dne
  systemctl restart slovo
  sleep 2
  systemctl is-active --quiet slovo || { journalctl -u slovo -n 40 --no-pager; exit 1; }'

echo "==> Health check"
# On the very first deploy Caddy is still fetching the TLS certificate, so give it a minute.
for i in $(seq 1 30); do
  if curl -fsS --max-time 5 "https://${DOMAIN}/healthz" >/dev/null 2>&1; then
    echo "https://${DOMAIN} is up"
    exit 0
  fi
  sleep 2
done
echo "https://${DOMAIN}/healthz did not answer. The service is running; check DNS and Caddy (journalctl -u caddy)." >&2
exit 1
