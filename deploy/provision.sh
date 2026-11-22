#!/usr/bin/env bash
# One-time setup of a fresh Ubuntu server. Runs as root on the server:
#   mise run provision      (pipes this file over ssh)
# Safe to re-run.
set -euo pipefail
: "${DOMAIN:?DOMAIN must be set}"
export DEBIAN_FRONTEND=noninteractive

echo "==> Packages"
apt-get update -q
apt-get install -y -q curl gnupg ca-certificates sqlite3 ufw bubblewrap debian-keyring debian-archive-keyring apt-transport-https

if ! command -v caddy >/dev/null; then
  echo "==> Caddy"
  curl -1sLf https://dl.cloudsmith.io/public/caddy/stable/gpg.key \
    | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -1sLf https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt \
    > /etc/apt/sources.list.d/caddy-stable.list
  apt-get update -q
  apt-get install -y -q caddy
fi

if [ ! -f /swapfile ]; then
  echo "==> 1 GB swap (small server; the Claude and Codex CLIs need headroom)"
  fallocate -l 1G /swapfile
  chmod 600 /swapfile
  mkswap /swapfile >/dev/null
  swapon /swapfile
  echo "/swapfile none swap sw 0 0" >> /etc/fstab
fi

echo "==> Firewall"
ufw allow OpenSSH >/dev/null
ufw allow 80/tcp >/dev/null
ufw allow 443/tcp >/dev/null
ufw --force enable >/dev/null

echo "==> App user and directories"
id slovo >/dev/null 2>&1 || useradd --system --home-dir /var/lib/slovo --create-home --shell /usr/sbin/nologin slovo
install -d -o slovo -g slovo -m 750 /var/lib/slovo
install -d -m 755 /opt/slovo
install -d -m 700 /etc/slovo
install -d -m 700 /var/backups/slovo

echo "==> Claude Code CLI (for the slovo user)"
if [ ! -x /var/lib/slovo/.local/bin/claude ]; then
  sudo -u slovo -H bash -c 'curl -fsSL https://claude.ai/install.sh | bash'
fi
sudo -u slovo -H /var/lib/slovo/.local/bin/claude --version

# Pinned: the server relies on `codex exec` flags and the generated_images layout of this release.
CODEX_RELEASE=rust-v0.170.0
echo "==> Codex CLI ${CODEX_RELEASE} (draws the illustrations)"
if [ "$(cat /usr/local/lib/codex-release 2>/dev/null)" != "$CODEX_RELEASE" ]; then
  tmp=$(mktemp -d /var/tmp/codex.XXXXXX)  # /tmp is RAM-backed and too small on a 512 MB server
  base="https://github.com/openai/codex/releases/download/${CODEX_RELEASE}"
  # The image tool runs through codex-code-mode-host, which must sit next to codex.
  for bin in codex codex-code-mode-host; do
    curl -fsSL -o "$tmp/$bin.tar.gz" "$base/$bin-x86_64-unknown-linux-musl.tar.gz"
    tar -xzf "$tmp/$bin.tar.gz" -C "$tmp"
    install -m 755 "$tmp/$bin-x86_64-unknown-linux-musl" "/usr/local/bin/$bin"
  done
  rm -rf "$tmp"
  echo "$CODEX_RELEASE" > /usr/local/lib/codex-release
fi
codex --version
install -d -o slovo -g slovo -m 700 /var/lib/slovo/.codex

echo "==> systemd unit"
cat > /etc/systemd/system/slovo.service <<'UNIT'
[Unit]
Description=Slovo dne
After=network-online.target
Wants=network-online.target

[Service]
User=slovo
Group=slovo
EnvironmentFile=/etc/slovo/env
Environment=HOME=/var/lib/slovo
Environment=PATH=/var/lib/slovo/.local/bin:/usr/local/bin:/usr/bin:/bin
WorkingDirectory=/var/lib/slovo
ExecStart=/opt/slovo/slovo-dne
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/slovo
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable slovo >/dev/null

echo "==> Caddy site (its own file; the server may host other apps' sites too)"
install -d -m 755 /etc/caddy/sites
cat > /etc/caddy/sites/slovo.caddy <<CADDY
${DOMAIN} {
	encode zstd gzip
	reverse_proxy 127.0.0.1:3000
}
CADDY
touch /etc/caddy/Caddyfile
# Older setups wrote this site straight into the main Caddyfile: take it out,
# so it isn't defined twice, and leave everything else in the file alone.
awk -v start="${DOMAIN} {" '$0 == start { skip = 1; next } skip && $0 == "}" { skip = 0; next } !skip' \
  /etc/caddy/Caddyfile > /etc/caddy/Caddyfile.new
mv /etc/caddy/Caddyfile.new /etc/caddy/Caddyfile
grep -qxF 'import /etc/caddy/sites/*.caddy' /etc/caddy/Caddyfile \
  || printf '\nimport /etc/caddy/sites/*.caddy\n' >> /etc/caddy/Caddyfile
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null
systemctl reload caddy || systemctl restart caddy

echo "==> Nightly backup (03:15, keeps 14 days)"
cat > /usr/local/bin/slovo-backup <<'BACKUP'
#!/bin/sh
set -e
dir=/var/backups/slovo
ts=$(date +%F)
sqlite3 /var/lib/slovo/slovo.db ".backup '$dir/slovo-$ts.db'"
if [ -d /var/lib/slovo/images ]; then
  tar -C /var/lib/slovo -czf "$dir/images-$ts.tgz" images
fi
find "$dir" -type f -mtime +14 -delete
BACKUP
chmod 755 /usr/local/bin/slovo-backup
echo "15 3 * * * root /usr/local/bin/slovo-backup" > /etc/cron.d/slovo-backup

echo "==> Done. Next: mise run codex-login (once), then mise run deploy"
