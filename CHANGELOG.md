# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.0.4] - 2026-12-27

### Fixed

- A word too long for its line, such as "Weihnachtsgebäck" on a card in the word list, is hyphenated at a syllable instead of being cut off at the edge.

## [0.0.3] - 2026-12-21

### Fixed

- A word's conjugation table no longer replays its entry animation every 3 seconds while the sentences are being written.
- A word's example sentences are no longer rebuilt each time the page fetches the word again, while a picture is being drawn or after saving.
- Text typed into the "Nový obrázek" dialog stays put when the page fetches a new copy of the word in the background.
- Searching the word list keeps the cards it still shows instead of rebuilding them all.

## [0.0.2] - 2026-12-20

### Added

- The server sends OpenTelemetry traces over OTLP/HTTP when `OTEL_EXPORTER_OTLP_ENDPOINT` is set. Without it, it only logs, as before. Each HTTP request is a span named after its route, and it continues a reverse proxy's `traceparent`. Each background job is a trace of its own, linked to the request that started it. Each LLM call is a `chat` span with the provider, model, token counts and finish reason, plus `error.type` when the next provider had to answer. See "Tracing" in the README.

### Changed

- Log lines start with the fields of the span they belong to, such as the route or the word's id.

## [0.0.1] - 2026-12-20

The first release from this repository, as static Linux binaries for x86_64 and aarch64. Deployment moved to a separate server repository.

### Added

- Every word has a word class and its grammar, and the quiz asks about it: German articles, verb forms, comparatives, Spanish adjective agreement, German prepositions' cases and word order after conjunctions.
- You can choose what the picture shows and steer each redraw.

### Changed

- The LLM is called through its API (Gemini, then Groq), no longer through the Claude Code CLI. When every provider fails, the page says why each one did.

[Unreleased]: https://github.com/sukovanej/slovo-dne/compare/v0.0.4...HEAD
[0.0.4]: https://github.com/sukovanej/slovo-dne/compare/v0.0.3...v0.0.4
[0.0.3]: https://github.com/sukovanej/slovo-dne/compare/v0.0.2...v0.0.3
[0.0.2]: https://github.com/sukovanej/slovo-dne/compare/v0.0.1...v0.0.2
[0.0.1]: https://github.com/sukovanej/slovo-dne/releases/tag/v0.0.1
