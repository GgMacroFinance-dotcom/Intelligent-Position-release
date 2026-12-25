<div align="center">

<img src="docs/assets/readme/logo.png" width="96" alt="I.P. icon: one coordinator node linked to three role nodes">

# intelligent-position (I.P.)

**An open-source, AI-native organization: roles are staffed by digital workers, and people step in only to decide.**

One Rust process runs a whole team: a coordinator delegates, workers do the work, and decision cards go to a person.

[![rust](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/workflows/rust.yml/badge.svg)](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/actions/workflows/rust.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![App](https://img.shields.io/github/v/release/GgMacroFinance-dotcom/Intelligent-Position-release?label=App&color=2f5bd3)](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange?logo=rust)](rust/)
[![Stars](https://img.shields.io/github/stars/GgMacroFinance-dotcom/Intelligent-Position-release?style=social)](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/stargazers)

[Quick start](#quick-start) · [Download the app](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest) · [Architecture](#architecture) · [Contributing](#contributing) · [中文](README.md)

<img src="docs/assets/readme/app-home.webp" width="860" alt="Desktop app home: the coordinator is the sun in the middle and each digital worker is a planet orbiting it; pending items are in the top-left corner">

<sub>Desktop app home (demo data): the coordinator in the middle, each digital worker a planet, things waiting for you in the top-left.</sub>

</div>

> This is a short English entry point. The Chinese [README](README.md) and the documents under [`docs/ip/`](docs/ip/) are the primary, maintained versions; design documents are in Chinese only. Last checked against `main` on 2026-12-02.

## What it is

I.P. is an open-source, self-hosted runtime for an "AI-native organization": roles in a company are staffed by digital workers (agents), and people step in only at decision points.

- **One Rust process** (`ip serve`) runs on a Linux host. Each agent is an async task inside it, not a separate process.
- **Two layers.** A coordinator agent on the strongest cloud model takes requests, delegates tasks and summarizes. Worker agents on cheaper models fetch data, write reports and run tools. Worker models can later be swapped for small role-specific models by changing an endpoint.
- **Routing proposes, people decide.** Requests are matched by human-written rules first, then by a model; when unsure, a decision card goes to a person.
- **One config file.** Roles, agents, models, data sources, MCP servers and budgets live in `ip.yaml`. API keys come only from environment variables.
- **Roles.** The main showcase is a macro research analyst that pulls macro data and writes reports with sources and observation dates. A second role, ops / testing, is live and on duty on the maintainer's own model relay. Nine more roles (doc writing, data organizing, middle-school maths, SEO, legal assistant, corporate counsel, finance, model post-training, AI infra) have each completed one full coordinator-to-worker run with real models on fictional material ([record](docs/ip/acceptance-2026-12-14-roles.md), Chinese).

What it is **not**: there is no hosted service to sign up for, no published crate, and no stable API yet.

## Current status

"Real" below means run with real models and real data; anything else says so.

| Part | Status |
| --- | --- |
| Macro research role (coordinator delegates, analyst fetches data and writes a report, coordinator summarizes) | Ran end to end once with real models and US data on 2026-11-11 ([record](docs/ip/acceptance-2026-11-11.md), Chinese) |
| Evaluation (`ip eval`) | A two-question smoke set has been run with real models repeatedly and catches obvious regressions. Models are compared on a 16-question macro set. First comparison on 2026-11-30: `gpt-6-luna` 10/16, `gpt-6-astra` 9/16 by the automated checks ([record](docs/ip/evals/2026-11-30-macro-models/README.md), Chinese). On 2026-12-01, after the checks were fixed, each model was run once more: luna 13/16, astra 11/16 as scored at run time. The 8 failures were read one by one and were all grader faults, not model errors; after five more grader fixes made against these reports, re-scoring the same reports without calling the models again gives 16/16 for both. astra costs about 110 times more per question, so the analyst stays on luna ([record](docs/ip/evals/2026-12-01-macro-rerun/README.md), Chinese) |
| China data (National Bureau of Statistics) | Fetched for real on 2026-11-15 from a network inside China, and on 2026-11-21 through the hosted data API from outside China ([record](docs/ip/acceptance-2026-11-21-hosted-nbs.md), Chinese); running the open-source `macro-mcp` locally on a host outside China has not been tested |
| Sandbox network isolation | Automated tests on machines with bubblewrap; not verified on the acceptance host |
| Slack channel | One real run in a public channel of a real workspace (2026-11-16, [record](docs/ip/acceptance-2026-11-16-slack.md), Chinese). It connected through a local forwarder and the reply contained no real data; private channels and DMs not tested |
| Ops / testing role | Live (maintainer's decision, 2026-12-02). Since 2026-11-24 it has run on the host of the maintainer's own model relay: a daily check, a daily upstream-model check, a nightly report, a weekly new-release check and a monthly model-price check; verified read-only on 2026-12-01 ([record](docs/ip/acceptance-2026-12-01-ops.md), Chinese). A three-question smoke set scores 3/3 with `gpt-6-luna` in two runs after a grader fix ([record](docs/ip/evals/2026-12-01-ops-smoke/README.md), Chinese). Decision cards sent by the agent have not been answered yet, and scheduled runs are not retried when the model endpoint is overloaded |
| Codex engine (used by the ops / testing role) | One real run on the sample project `examples/ops-demo` (2026-11-14, [record](docs/ip/acceptance-2026-11-14-codex.md), Chinese); the message was sent from the console, not through Slack |
| Agent memory | Implemented and on by default; one real-model run of the whole flow (2026-11-15). On 2026-11-24, three real-model runs checked that the analyst follows a rule from the merged role memory; only one rule was tested ([record](docs/ip/evals/2026-11-24-memory-follow/README.md), Chinese) |
| Flutter apps (`apps/flutter/`) | In development. The Linux build ran end to end against a local `ip serve` with a **fake** model. Android and iOS builds compile. On 2026-12-01 the layout was checked on one physical iPad Pro (full-screen portrait and landscape, and the drawer in a 375 pt window); layout and touch gestures have not been checked on a physical iPhone or Android device. On 2026-12-02 a release-signed Android build on a physical phone, paired with a real host, received a lock-screen push; a TestFlight build has not received one ([`docs/ip/apps-plan.md`](docs/ip/apps-plan.md), F-21, Chinese). macOS and Windows have not been built. Details in [`apps/flutter/README.md`](apps/flutter/README.md) (Chinese) |
| Role-specific small models | Not started; only the endpoint hook exists |

## Quick start

You need Linux, Rust 1.85+, Node.js 18.17+ (for the data tools in `macro-mcp/`), PostgreSQL 14+ (no extensions) and bubblewrap. To run everything in containers instead, see [Docker deployment](docs/ip/deploy-docker.md) (Chinese). Once it is running, the [user guide](docs/ip/user-guide.md) (Chinese) covers day-to-day use: the console, decision cards, giving agents files, phones and Slack, and changing roles and rules.

```bash
git clone https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release.git
cd Intelligent-Position-release/rust && cargo build --release --locked
cp ip.example.yaml ip.yaml
```

Database. If you already run PostgreSQL, point `IP_DATABASE_URL` at it. Otherwise start a local one (development only; use a real password, a persistent volume and backups for anything long-lived):

```bash
docker run -d --name ip-pg -e POSTGRES_PASSWORD=ip -p 127.0.0.1:5432:5432 postgres:17
export IP_DATABASE_URL='postgres://postgres:ip@127.0.0.1:5432/postgres'
```

Sandbox. Install bubblewrap (`sudo apt-get install -y bubblewrap`). Keys go in environment variables only:

```bash
export OPENAI_API_KEY=...
```

Check, then start:

```bash
./target/release/ip check --config ip.yaml   # prints ✓ / ! / ✗; connects to the database and creates tables, but calls no model
./target/release/ip serve --config ip.yaml   # listens on 127.0.0.1:7878
```

Open `http://127.0.0.1:7878/` and send the macro analyst a message, for example "comment on this month's CPI". The console UI is in Chinese.

FRED series need your own FRED API key ([free](https://fred.stlouisfed.org/docs/api/api_key.html)): `export FRED_API_KEY=...` before starting. Without it the analyst writes "not obtained" for FRED; the other sources work. The WhichAPI hosted service is an optional alternative: `export WHICHAPI_API_KEY=...`. To use a non-OpenAI provider, add an OpenAI-compatible endpoint under `endpoints` in `ip.yaml`.

## Architecture

```mermaid
flowchart TB
    entry["Entry: web console, Slack thread, schedules"]
    card(["Decision card: a person picks once"])
    subgraph ip["One Rust process (ip serve)"]
        router{"Router: rules, semantic match, fallback"}
        coord["Coordinator: take request, delegate, summarize"]
        subgraph exec["Workers: one async task each"]
            macro["Macro analyst"]
            ops["Ops / testing"]
        end
    end
    models["Model endpoints: OpenAI Responses or OpenAI-compatible"]
    tools["Shell and file tools in a bubblewrap sandbox, network off by default"]
    data["MCP servers and data sources"]
    store[("PostgreSQL: append-only event log")]
    entry --> router
    router -- "rule hit" --> exec
    router -- "no hit" --> coord
    router -. "unsure" .-> card
    coord -- "create_task" --> exec
    exec -- "update_task" --> coord
    coord --> models
    exec --> models
    exec --> tools
    macro --> data
    exec --> store
```

- **Rust** (`rust/`, 13 crates): runtime, store, tools and sandbox, model clients, router, server. See [`rust/README.md`](rust/README.md) (Chinese).
- **Web console**: plain JavaScript compiled into the `ip` binary, served at `/`.
- **Flutter apps** (`apps/flutter/`): one codebase for Android, iOS, macOS, Windows and Linux; the UI has English strings.
- **MCP**: `ip` is an MCP client for data sources, and serves `/mcp` to external engines such as Codex with a per-turn token.

## Security and limitations

- Keys and passwords only in environment variables or your platform's secret settings; never in the repository, issues or PRs.
- The sandbox is on by default. `sandbox.mode: none` runs model-generated shell commands directly with the service account's permissions and no per-command resource limits. Use it only in a throwaway development environment with no sensitive data. If the sandbox cannot start, `ip check` fails; the server does not fall back to `none`.
- `/mcp` requires a per-turn token. Its local-`Host` allowlist is a DNS-rebinding guard, not a guarantee that only local clients can connect: that depends on the listen address, port publishing and any reverse proxy. Do not forward `/mcp` through a public proxy.
- Code in security-sensitive paths has not yet been independently reviewed by a second engineer; see [issue #111](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/111) for the latest review.
- To report a vulnerability, see [`SECURITY.md`](SECURITY.md). Do not open a public issue.

## Contributing

- Read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md) (Chinese). Open work is listed in [`docs/ip/backlog.md`](docs/ip/backlog.md); say on the issue before you pick something up.
- One change per PR, kept small. Sign every commit (`git commit -s`); the `dco` check enforces it.
- Before a PR that touches `rust/`, run in `rust/`: `cargo fmt --all --check`, `cargo clippy --all-targets --locked`, `cargo test --locked` (tests need a PostgreSQL in `IP_TEST_DATABASE_URL`).
- PRs that touch the sensitive paths listed in `rust/CONTRIBUTING.md` (tools and sandbox, tokens and auth, MCP, external channels and engines, push) need an engineer to read the code before merging.
- Issues and PRs in English or Chinese are both welcome. Code comments and docs are in Chinese; identifiers are in English.
- If you change install steps, dependencies or security defaults, update both this file and the Chinese README.

## License

Apache-2.0, see [LICENSE](LICENSE). `macro-mcp/` is MIT, see [macro-mcp/LICENSE](macro-mcp/LICENSE).
