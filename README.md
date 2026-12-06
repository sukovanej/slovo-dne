# Slovo dne

A private web app for two people who teach each other one word a day. Bob learns German and Alice learns Spanish, with Czech as the shared language. Every day you add one Czech term. Haiku suggests the German and Spanish translations. Saving is instant. In the background, Haiku writes example sentences and Codex draws an illustration. Each of you then plays a daily 10-question quiz.

- Backend: Rust (axum, SQLite through rusqlite). The frontend is embedded in the single binary.
- Frontend: Solid 2 with `@solidjs/router` 2 on plain Vite.
- AI: the Claude Code CLI (`claude -p --model haiku`) with a token from `claude setup-token`. Setting `AI_BACKEND=api` switches to a Console API key.
- Images: the Codex CLI (`codex exec` with its built-in image generation) on your ChatGPT subscription. The server resizes each picture to a JPEG in `DATA_DIR/images`.
- Tooling: [mise](https://mise.jdx.dev) installs Rust, Node, pnpm, zig, cargo-zigbuild and sccache, and runs every task. Cargo builds go through sccache, so worktrees reuse compiled dependencies.

## Local development

```bash
mise install
mise run install
mise run dev
```

Open http://localhost:5173. Without Google credentials, log in through the dev route:
`http://localhost:5173/auth/dev?email=<BOB_EMAIL>`. It only works while `DEV_LOGIN=1`, which is the local default and is never set in production.

By default, local AI calls return canned data and images are placeholders (`AI_BACKEND=mock`, `IMAGE_BACKEND=mock`). To use the real services, put `AI_BACKEND=cli` and `IMAGE_BACKEND=codex` in `.env`. The latter draws with your local Codex login.

Other tasks: `mise run check` (typecheck, clippy, tests), `mise run build:release`, `mise tasks` for the full list.

## Secrets: `.env`

Keep every secret in `.env` in the repo root. Git ignores it, and mise loads it.

```dotenv
CLAUDE_TOKEN=...            # from `claude setup-token`, valid for a year
BOB_EMAIL=...
ALICE_EMAIL=...
GOOGLE_CLIENT_ID=...
GOOGLE_CLIENT_SECRET=...
DEPLOY_HOST=root@<server-ip>
```

The server passes `CLAUDE_TOKEN` only to the `claude` subprocess. It is never exported to your shell, so it can't replace your own Claude Code login.

### Google OAuth client

1. In [Google Cloud Console](https://console.cloud.google.com/), create a project, e.g. "slovo-dne".
2. Under **APIs & Services → OAuth consent screen**, choose External and fill in the app name and your email. Under Audience, add both Gmail addresses as test users. In "Testing" status, only those two accounts can sign in. The server also checks the allowlist.
3. Under **Credentials → Create credentials → OAuth client ID → Web application**:
   - Authorized redirect URIs: `https://slovo.example.com/auth/callback` and, for local testing, `http://localhost:5173/auth/callback`
4. Copy the client ID and secret into `.env`.

## Deploying to the server

1. Create an Ubuntu server and add your SSH key. The cheapest size is enough, because nothing compiles on the server.
2. DNS: wherever `example.com` is managed, add an `A` record `alice` pointing at the server's IP.
3. Put `DEPLOY_HOST=root@<ip>` in `.env`.
4. Run the one-time setup. It installs Caddy, the firewall, a `slovo` system user, the Claude and Codex CLIs, a systemd unit and a nightly backup. The Caddy site goes into its own file, `/etc/caddy/sites/slovo.caddy`, imported from the main Caddyfile, so other apps on the same server keep theirs:

   ```bash
   mise run provision
   ```

   Then log the server's Codex into your ChatGPT account. It prints a code to enter at the URL it shows:

   ```bash
   mise run codex-login
   ```

5. Build and ship:

   ```bash
   mise run deploy
   ```

   This cross-compiles a static Linux binary on your Mac with cargo-zigbuild. It uploads the binary and `/etc/slovo/env`, which is generated from `.env`, then restarts the service and checks `https://slovo.example.com/healthz`. Caddy obtains the HTTPS certificate on its own once DNS resolves.

Logs: `mise run logs`. Backups land in `/var/backups/slovo` on the server (the database and images, last 14 days).

## How the quiz picks questions

Each word yields two possible questions, one in each direction. Up to 10 are drawn without repeats, weighted toward words from the last few days and words you missed recently. Wrong options come from your other words first. When there aren't enough, the 4 AI-generated distractors stored with each word fill the gap. Only the first attempt each day counts. A day runs until 2:00 the next night (Prague time), so a quiz played just after midnight still counts for the day before. A skipped day shows as a gap in the chart and resets the streak.

## Background jobs

Saving a word returns immediately. Two jobs then run on the server:

- Examples: Haiku writes 3 German and 3 Spanish sentences plus the quiz distractors. This takes about 3 to 5 s.
- Illustration: Codex draws a picture from a brief that Haiku wrote during the suggestion step. This takes about 30 to 50 s. Only one drawing runs at a time.

The word page polls every 3 s until both are done. "Nový obrázek" draws a fresh picture. If the server restarts mid-job, it resumes unfinished jobs on startup.

## GitHub Actions

- **CI** (`ci.yml`) runs on every push to `main` and on pull requests: frontend typecheck, clippy and tests.
- **Release** (`release.yml`) runs when you push a `v*` tag. It cross-compiles the binary, deploys it to the server with `deploy/deploy.sh` and publishes a GitHub release with the binary attached. "Run workflow" on the Actions tab redeploys the current `main` without a release.
- **Provision** (`provision.yml`) is started by hand. It runs `deploy/provision.sh` on the server and is safe to re-run.

To release a new version:

```bash
git tag v0.2.0
```

```bash
git push origin v0.2.0
```

Repository secrets: `SSH_PRIVATE_KEY` (a deploy key used only by Actions; its public half is in the server's `authorized_keys`), `SSH_KNOWN_HOSTS`, `DEPLOY_HOST`, `CLAUDE_TOKEN`, `BOB_EMAIL`, `ALICE_EMAIL`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`. The Codex login can't run in Actions because it needs you to enter a device code. After the first provisioning, run `mise run codex-login` once from your machine.
