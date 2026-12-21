# Slovo dne

A small web app for two people who teach each other one word a day. One learns German and the other Spanish, with Czech as the shared language. Every day you add one Czech term. An LLM suggests the German and Spanish translations. Saving is instant. In the background, the LLM writes example sentences and Codex draws an illustration. Each of you then plays a daily 10-question quiz.

- Backend: Rust (axum, SQLite through rusqlite). The frontend is embedded in the single binary.
- Frontend: Solid 2 with `@solidjs/router` 2 on plain Vite.
- AI: LLM APIs through the [genai](https://github.com/jeremychone/rust-genai) crate, with a strict JSON schema. `AI_BACKEND` lists the providers in the order to try them; production uses `gemini,groq`. A request that fails on one provider, after its retries, goes to the next. The providers, each with its own key and default model:
  - `gemini`: `gemini-3.5-flash-lite` on Google's free tier, with `GEMINI_API_KEY`. It wrote the best Czech of the free options. Google may use free-tier prompts to improve its products.
  - `groq`: `openai/gpt-oss-120b` on Groq's free plan, with `GROQ_API_KEY`. Weaker Czech, but its own fixed limits.
  - `openrouter`: `nvidia/nemotron-3.5-super-vl:free` on OpenRouter's free tier, with `OPENROUTER_API_KEY`. Free models there share upstream pools that get overloaded.
  - `anthropic`: Claude Haiku (`claude-haiku-5-5`), with `ANTHROPIC_API_KEY`. Paid.

  `AI_MODEL` and `AI_REASONING` (`none`, `low`, `medium`, `high`) override the first provider's model and reasoning effort. The model must accept `reasoning_effort` and strict structured outputs. The default effort is `low`, and `none` for the OpenRouter model, which otherwise reasons past the token budget.
- Images: the Codex CLI (`codex exec` with its built-in image generation) on your ChatGPT subscription. The server resizes each picture to a JPEG in `DATA_DIR/images`.
- Tooling: [mise](https://mise.jdx.dev) installs Rust, Node, pnpm, zig, cargo-zigbuild and sccache, and runs every task. Cargo builds go through sccache, so worktrees reuse compiled dependencies.

## Local development

```bash
mise install
mise run install
mise run dev
```

Open http://localhost:5173. Without Google credentials, log in through the dev route:
`http://localhost:5173/auth/dev?email=alice@example.com`, or an address from your `ALLOWED_USERS`. It only works while `DEV_LOGIN=1`, which is the local default and is never set in production.

By default, local AI calls return canned data and images are placeholders (`AI_BACKEND=mock`, `IMAGE_BACKEND=mock`). To use the real services, put `AI_BACKEND=groq` and `IMAGE_BACKEND=codex` in `.env`. The latter draws with your local Codex login.

Other tasks: `mise run check` (typecheck, frontend and backend tests, clippy), `mise run build:release`, `mise tasks` for the full list.

## Secrets: `.env`

Keep every secret in `.env` in the repo root. Git ignores it, and mise loads it.

```dotenv
GEMINI_API_KEY=...          # from aistudio.google.com/apikey, free tier
GROQ_API_KEY=...            # from console.groq.com/keys, free plan
OPENROUTER_API_KEY=...      # optional, for AI_BACKEND=openrouter
GOOGLE_CLIENT_ID=...
GOOGLE_CLIENT_SECRET=...
ALLOWED_USERS=you@example.com:de:You,partner@example.com:es:Partner
START_DATE=2026-01-01       # optional: the word list shows every day since then that still lacks a word
```

`ALLOWED_USERS` lists the two people who may sign in, as `email:language:name`, where the language is `de` or `es`. Without it, local runs use `alice@example.com` (Spanish) and `bob@example.com` (German).

Two words a day use a few percent of the free limits. Groq's free plan, for instance, allows about 10 requests a minute, 100 a day and 8K tokens a minute; your exact limits are at console.groq.com/settings/limits. The server sends one AI request at a time. It retries rate limits (waiting as long as the provider's `retry-after` asks), server errors and dropped connections. Each provider gets 20 s for a suggestion and 3 minutes for the background job before the next one is asked. Each call logs its token counts.

### Google OAuth client

1. In [Google Cloud Console](https://console.cloud.google.com/), create a project, e.g. "slovo-dne".
2. Under **APIs & Services → OAuth consent screen**, choose External and fill in the app name and your email. Under Audience, add both users' Gmail addresses as test users. In "Testing" status, only those two accounts can sign in. The server also checks the allowlist.
3. Under **Credentials → Create credentials → OAuth client ID → Web application**:
   - Authorized redirect URIs: `https://<your host>/auth/callback` and, for local testing, `http://localhost:5173/auth/callback`
4. Copy the client ID and secret into `.env`.

## Running in production

Each release on GitHub has static Linux binaries for x86_64 and aarch64 with the frontend built in. The server needs nothing else, except the Codex CLI on its `PATH` (or at `CODEX_BIN`) for `IMAGE_BACKEND=codex`, logged in once with `codex login --device-auth` as the user the server runs as.

The binary reads its settings from the environment:

| Variable | Production value |
| --- | --- |
| `BIND` | `127.0.0.1:3000`, behind a reverse proxy that terminates TLS |
| `PUBLIC_URL` | `https://<your host>` |
| `DATA_DIR` | where the SQLite database and images live |
| `ALLOWED_USERS` | `email:language:name` for each of the two users |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | the OAuth client |
| `AI_BACKEND` | `gemini,groq`, with `GEMINI_API_KEY` and `GROQ_API_KEY` |
| `IMAGE_BACKEND` | `codex`, with `CODEX_BIN` and `CODEX_HOME` if not the defaults |
| `START_DATE` | optional, `YYYY-MM-DD` |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | optional, an OpenTelemetry collector such as `http://localhost:4318` |

Keep `DEV_LOGIN` unset in production. `GET /healthz` answers `ok` once the server is up, and `slovo-dne --version` prints the version. Back up `DATA_DIR`: the database (with `sqlite3 slovo.db ".backup …"` while it runs) and the `images` folder.

## Tracing

With `OTEL_EXPORTER_OTLP_ENDPOINT` set, the server sends OpenTelemetry traces over OTLP/HTTP (protobuf) to that collector. Without it, the server only logs. Each HTTP request is a span named after its route, such as `POST /api/words`, and continues a trace from a reverse proxy's `traceparent` header. Each background job is a trace of its own, linked to the request that started it. Every LLM call is a `chat` span with the GenAI attributes: provider, model, token counts, finish reason, and `error.type` when the provider failed and the next one was asked.

The exporter reads the standard variables: `OTEL_EXPORTER_OTLP_HEADERS` for a vendor's API key, `OTEL_SERVICE_NAME` (default `slovo-dne`), `OTEL_RESOURCE_ATTRIBUTES` and `OTEL_TRACES_SAMPLER`. `OTEL_SDK_DISABLED=true` turns it off. `RUST_LOG` filters spans as it filters logs.

## How the quiz picks questions

Each word yields two possible questions, one in each direction. A word with grammar to ask about adds a grammar question:

- a German noun without its article: pick der, die or das. Spanish nouns get none, because el or la is a coin toss.
- a verb form for a given person and tense ("wir … (gehen)"). For a German perfect, one wrong option uses the other auxiliary ("habe gegangen" for "bin gegangen").
- a German adjective's comparative or superlative, against "mehr müde" and "am meisten müde".
- the Spanish adjective form that agrees with a noun ("unas chicas … (cansado)"), for adjectives with four different forms.
- the case a German preposition takes.
- the word order after a German conjunction ("weil ich heute müde bin" or "weil ich bin heute müde").
 Up to 10 questions are drawn without repeats, weighted toward words from the last few days and words you missed recently. A grammar question is the only one about its word in that quiz, since a translation would give its answer away. With a third possible question, these words come up a little more often than others.

Wrong translation options come from your other words of the same class first, then the 4 AI-generated distractors stored with each word, then any other word. Wrong verb forms are the other persons' forms, then forms of the other tense. Only the first attempt each day counts. A day runs until 2:00 the next night (Prague time), so a quiz played just after midnight still counts for the day before. A skipped day shows as a gap in the chart and resets the streak.

## Background jobs

Saving a word returns immediately. Two jobs then run side by side on the server:

- Examples: the LLM writes 3 German and 3 Spanish sentences, the quiz distractors and the word's grammar. This takes a few seconds, longer when Groq rate-limits it.
- Illustration: Codex draws a picture from a brief that the LLM wrote during the suggestion step. This takes about 30 to 50 s. Only one drawing runs at a time.

Every word has one of the ten Czech word classes (noun, verb, adjective, adverb, pronoun, numeral, preposition, conjunction, particle, interjection) or is a phrase, for expressions of several words ("Guten Appetit"). The suggestion step proposes one. A class you click stays, until the Czech word changes; otherwise the AI decides it again whenever the word changes. The `grammar` column holds the class and its grammar as one JSON value, so they can't disagree: `{"noun":{"de":"masculine","es":"feminine"}}`, `{"verb":{"de":{"present":{"first_singular":"gehe",…},"past":{…},"perfect":{…}},"es":{…}}}`, `{"adjective":{"de":{"comparative":"müder","superlative":"am müdesten"},"es":{"masculine_singular":"cansado",…}}}`, `{"preposition":{"de":"dative"}}`, `{"conjunction":{"de":"verb_last"}}`, or just the class, as in `"adverb"`. NULL means the word isn't classified yet. Once a noun's gender is known, `de` and `es` hold it without its article ("Tisch", "mesa") and the server puts the article back from the gender wherever the word is shown. Only the article you typed sets the gender ("die See" is the sea); the AI's guess just tells apart genders that share an article, like feminine and plural "die". A noun typed without an article ("Deutschland") or with a capitalized one, as in a name ("Der Spiegel"), has no gender. Spanish feminine nouns that take "el" ("el agua") have their own gender, `feminine_with_el`, and Spanish plural-only nouns are `masculine_plural` or `feminine_plural`, for "los" and "las". Verbs store six forms per tense: present, past (Präteritum, pretérito indefinido) and perfect with its auxiliary. Changing the word or its class rewrites the examples and the grammar.

The word page polls every 3 s until both are done. "Nový obrázek" draws a fresh picture. If the server restarts mid-job, it resumes unfinished jobs on startup.

## GitHub Actions

- **CI** (`ci.yml`) runs on every push to `main` and on pull requests: frontend typecheck and tests, clippy and backend tests.
- **Release** (`release.yml`) runs when you push a `v*` tag that matches the version in `server/Cargo.toml`. It cross-compiles both binaries and publishes a GitHub release with them attached.

To release a new version, bump `version` in `server/Cargo.toml`. In `CHANGELOG.md`, which follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), move the entries under `[Unreleased]` to a new `## [x.y.z] - YYYY-MM-DD` heading and add its compare link at the bottom. Merge, then:

```bash
git tag v0.0.2
```

```bash
git push origin v0.0.2
```
