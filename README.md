<div align="center">

<a href="https://openip.space">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hero-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/hero-light.webp">
    <img alt="OpenIP — People rotate out. The position remembers. AI-native organization runtime in Rust and Flutter." src="docs/assets/readme/hero-light.webp" width="100%">
  </picture>
</a>

<br/>

<p>
  <a href="https://openip.space"><img src="https://img.shields.io/badge/Website-openip.space-1F4A84?style=flat-square" alt="Website openip.space"></a>
  <a href="https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest"><img src="https://img.shields.io/github/v/release/GgMacroFinance-dotcom/Intelligent-Position-release?label=App&color=B48234&style=flat-square" alt="Latest App Release"></a>
  <a href="rust/"><img src="https://img.shields.io/badge/Rust-1.89%2B-1F4A84?style=flat-square&logo=rust&logoColor=white" alt="Rust 1.89+"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-524D46?style=flat-square" alt="License Apache-2.0"></a>
</p>

<p>
  <strong><a href="https://openip.space">Website</a></strong> &nbsp;·&nbsp;
  <a href="#quick-start">Quick Start</a> &nbsp;·&nbsp;
  <a href="#download-the-app">Download App</a> &nbsp;·&nbsp;
  <a href="#verified-positions">11 Positions</a> &nbsp;·&nbsp;
  <a href="#architecture">Architecture</a> &nbsp;·&nbsp;
  <a href="#roadmap">Roadmap</a> &nbsp;·&nbsp;
  <strong><a href="README.zh-CN.md">简体中文</a></strong>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/metrics-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/metrics-light.webp">
  <img alt="Measured Rust Harness Benchmarks: 3.2 ms startup, 12.5 MB idle RSS, 3.2 us ActionGate check, 4-12 KB per idle worker, 11 verified positions" src="docs/assets/readme/metrics-light.webp" width="100%">
</picture>

</div>

> [!NOTE]
> **Active development & honest disclosure.** OpenIP (`intelligent-position`) does not have a stable public API or hosted SaaS yet. Every claim below separates what has been verified with real models and live data from what has only been tested on synthetic fixtures or local mocks.

## Why OpenIP

Most agent frameworks ask how to make one agent finish a single task. **OpenIP asks a different question: can an organization's recurring positions be staffed by persistent digital workers, while humans step in only at decision gates?**

- **Two-layer execution.** A coordinator (*Chief of Staff*) on a frontier reasoning model takes requests, delegates tasks, and synthesizes deliverables. Worker positions run on fast, economical models to fetch data, execute tools, and draft reports—and can swap to domain-tuned small models by changing one endpoint.
- **Routing proposes, humans decide.** Incoming requests match human-written rules first, then optional semantic routing; whenever confidence is low or an action is high-risk (*ActionGate*), OpenIP surfaces a single-choice decision card. Human overrides generate rule drafts that take effect only after explicit approval.
- **Workers are async tasks, not OS processes.** Each idle digital worker takes 4–12 KB inside one `ip serve` Rust process, allowing hundreds of concurrent positions on a single 4-core host. Startup, memory, search, approval latency, and hub forwarding are all CI-gated benchmarks (`ip bench --check`).
- **One declarative manifest (`ip.yaml`).** Positions, workers, model endpoints, data sources, MCP servers, and daily USD budgets live in one config file. Shell commands run inside a `bubblewrap` sandbox with networking disabled by default; secrets live only in environment variables.
- **Append-only event log & role memory.** Every write appends to PostgreSQL before updating query projections—restarts never drop or duplicate messages. Seven-step position memory distills finished threads into role-level memory so the position retains institutional knowledge even as people rotate.
- **Built-in evaluation (`ip eval`).** Every position ships with deterministic smoke checks and programmatic grading so model or prompt changes can be compared objectively before rollout.

## Product Tour

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-cosmos.webp" alt="OpenIP Desktop Cosmos: Chief of Staff sun with orbital position planets, live progress track, and floating to-do card" width="100%">
      <br/><sub><b>Desktop Cosmos</b> — Chief of Staff sun, orbital positions, live progress track &amp; pending cards</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-workspace.webp" alt="OpenIP Agent Workspace: sub-agent squad sidebar, canary telemetry, and ActionGate Level 3 approval card" width="100%">
      <br/><sub><b>Position Workspace</b> — persistent sub-agents, live telemetry &amp; ActionGate approval cards</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-mobile.webp" alt="OpenIP iOS & Android app showing portrait -52 degree diagonal 3D 3-ring cosmos and landscape desktop-proportion mode" width="100%">
      <br/><sub><b>Mobile Companion (iOS &amp; Android)</b> — portrait <code>-52°</code> diagonal 3D rings &amp; landscape mini-desktop</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/assets/readme/gallery-console.webp" alt="OpenIP Built-in Multi-Node Web Console showing Hub and Outbound-WSS worker nodes, CPU/RAM/disk, and daily spend" width="100%">
      <br/><sub><b>Built-in Multi-Node Web Console</b> — Hub &amp; outbound-WSS nodes, telemetry &amp; daily spend (Chinese UI)</sub>
    </td>
  </tr>
</table>

<sub>Screenshots capture real Metal GPU Flutter builds and the embedded Web Console against realistic local fixture states.</sub>

## Verified Positions

Every position includes a charter, smoke evaluation set, and recorded acceptance trail. Here is the exact verification stage of all 11 positions:

| Position | Scope | Verification Status |
| --- | --- | --- |
| **Coordinator** (*Chief of Staff*) | Intake, task delegation, multi-worker synthesis, escalation via decision cards | Verified end-to-end with real models alongside all worker positions below |
| **Macro Research** | Pulls US & China macro series via `macro-mcp`; writes sourced reports with observation dates | Real models + real US/CN data ([acceptance](docs/ip/acceptance-2026-11-11.md)); 16-question eval suite |
| **Ops & Testing** | Daily health patrol, upstream model checks, release & pricing audits, nightly reports | **Live in production** on the maintainer's own model relay ([acceptance](docs/ip/acceptance-2026-12-01-ops.md)) |
| **9 Additional Positions**<br/>Doc Writing · Data Organizing · Middle-School Maths · SEO · Legal Assistant · Corporate Counsel · Finance · Post-Training · AI Infra | Scoped from hundreds of real hiring JDs for day-to-day execution workflows | Each completed one full coordinator → worker → summary run with real models on **synthetic materials** ([record](docs/ip/acceptance-2026-12-14-roles.md)) |

To add a new position, follow the [Role Playbook](docs/ip/role-playbook.md) *(Chinese)*: JD survey → charter → eval suite → real-model run.

## Quick Start

### Option A · Local Runtime (No Docker, No Root)

Run PostgreSQL, Team Context (`tcms`), and `ip serve` on your own machine (Linux / macOS, or WSL2 on Windows), bound strictly to `127.0.0.1` ([guide](docs/ip/local-runtime.md)):

On Linux, install and verify `bubblewrap` before setup. The local installer can generate `sandbox.mode: none` if no sandbox tool is found. Check `~/.ip/ip.yaml` before adding model credentials. See [isolation settings](docs/ip/local-runtime.md#6-安全).

You need Git and a current Python 3 for automatic version selection. Linux needs a working systemd user session for the background service. The [v0.8.0 runtime packages](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/tag/v0.8.0) include `ip` and `tcms`.

**macOS** — Install from a logged-in desktop using the current script below. For an existing v0.8.0 setup, see the [LaunchAgent upgrade instructions](docs/ip/local-runtime.md#41-一条命令). The original v0.8.0 installer lacks the locale fix.

```bash
curl -fsSL https://raw.githubusercontent.com/GgMacroFinance-dotcom/Intelligent-Position-release/main/rust/deploy/local/install.sh | sh
# Add your model API key to ~/.ip/secrets.env — the local service starts automatically
"$HOME/.ip/app/bin/ip" local status
```

### Option B · Docker or a Linux source build

For Docker, follow the [deployment guide](docs/ip/deploy-docker.md). A native Linux build needs Bash, Git, Rust 1.89+, C/C++ build tools, PostgreSQL 14+ and working `bubblewrap`. The sample enables the macro data server, so `ip check` also needs Node.js 18.17+ on `PATH` even before the first query. Run the commands from `rust/` after cloning. Keep the default isolation enabled. Run the [sandbox preflight](docs/ip/m2-acceptance.md#native-preflight) before compiling and confirm all four resource limits in `ip check`.

```bash
git clone https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release.git
cd Intelligent-Position-release/rust
cargo build --release --locked
cp -n ip.example.yaml ip.yaml
```

Set `IP_DATABASE_URL` to a database you can initialize. If you already have PostgreSQL, skip the container below. Otherwise, this example starts a disposable local development database. Use separate credentials, persistent storage and backups for long-term use. If port 5432 is taken, change the host port in both the mapping and the URL.

```bash
docker run -d --name ip-pg -e POSTGRES_PASSWORD=ip -p 127.0.0.1:5432:5432 postgres:17
export IP_DATABASE_URL='postgres://postgres:ip@127.0.0.1:5432/postgres'
docker exec ip-pg pg_isready -h 127.0.0.1 -U postgres
```

Wait for `accepting connections` before continuing. Repeat the last command if the database is still starting. The sample uses GLM. To use another model, update the endpoint and roles in `ip.yaml` and set the corresponding environment variable. `ip check` may create schemas and tables. It does not run an inference.

```bash
read -rs -p 'GLM_API_KEY: ' GLM_API_KEY && echo
export GLM_API_KEY
./target/release/ip check --config ip.yaml && ./target/release/ip serve --config ip.yaml
```

In another terminal run `curl -fsS http://127.0.0.1:7878/healthz` and check for `"status":"ok"`. Open [the local console](http://127.0.0.1:7878/) and select 小宏 (macro researcher). Follow the [first report check](docs/ip/m2-acceptance.md#first-report) to verify a reply and open the saved report using public Treasury data. This step calls the model and may incur charges. The console is in Chinese. Flutter supports English and Chinese.

<details>
<summary><b>Security and isolation</b></summary>

- Store keys and passwords **only** in environment variables or platform secret managers—never in configs, issues, or PRs.
- `sandbox.mode: none` runs model-generated shell commands directly under the service account without network isolation or per-command resource limits. Use it **only** in throwaway dev environments with no sensitive data. If `bubblewrap` cannot start, `ip check` fails and the server refuses to downgrade automatically.
- `/mcp` requires a per-turn runtime token and enforces a local `Host` allowlist against DNS rebinding. Do **not** expose `/mcp` through a public reverse proxy.
- Track [independent review](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/140) and [clean installation](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/127) separately. The [Chinese source guide](rust/README.md) has the full command reference. Both quick starts were checked against [1503f15](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/1503f15).

</details>

## Download the App

Native desktop and mobile clients connect directly to your own host (or multi-node Hub) for the orbital cosmos view, decision cards, reports, and push notifications. Grab the latest build from [Releases](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/releases/latest):

| Platform | Artifact | Notes |
| --- | --- | --- |
| **macOS** | `.dmg` | Signed |
| **Windows** | `Setup-*.exe` | Unsigned (SmartScreen prompt expected) |
| **Linux** | `linux-x64.tar.gz` | Prebuilt archive |
| **Android** | `.apk` | Release-signed |
| **iPhone / iPad** | TestFlight | Native portrait diagonal 3D rings + landscape desktop mode |

Source and platform verification notes live in [`apps/flutter/README.md`](apps/flutter/README.md).

## Architecture

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/arch-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/arch-light.webp">
    <img alt="OpenIP System Architecture: Multi-device Entry and Human Decision Card above a single Rust process (Router, Chief of Staff Coordinator, and Async Tokio Execution Layer across 11 positions) backed by Model Endpoints, 3.2 us ActionGate & bubblewrap Sandbox, MCP & Coding Engines, and PostgreSQL Event Log & 7-Step Role Memory." src="docs/assets/readme/arch-light.webp" width="100%">
  </picture>
</p>

- **Rust Harness ([`rust/`](rust/))**: 14 crates covering domain model, PostgreSQL event store, Tokio worker runtime, `bubblewrap` sandbox, ActionGate approvals, router, MCP client/server, multi-node Hub/Node relay, and Web Push relay.
- **Embedded Web Console (`rust/web/`)**: Zero-build vanilla JS compiled into the `ip` binary with TypeScript types generated from Rust via `ts-rs`.
- **Flutter Clients ([`apps/flutter/`](apps/flutter/))**: One codebase targeting macOS, Windows, Linux, iOS, and Android with English and Chinese localization and Metal/Impeller cosmos rendering.
- **Macro Data MCP ([`macro-mcp/`](macro-mcp/))**: Standalone MIT-licensed MCP server exposing 13 US & China macroeconomic series tools.

## Honest Status Ledger

Macro Research and Ops & Testing have run on real data. Nine other positions completed end-to-end runs with synthetic material. App development and model evaluation proceed in parallel. Independent installation and code reviews remain open.

**16 macro tasks** · [December 1, 2026 report](docs/ip/evals/2026-12-01-macro-rerun/README.md). Both models attempted all 16 tasks. The first scores used [#143](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/143). After five grader fixes, [#145](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/145) rescored the same outputs without calling either model again.

| Model | Original pass / fail | Rescored pass / fail | Total cost | Approx. total time |
| --- | --- | --- | --- | --- |
| gpt-6-luna | 13 / 3 | 16 / 0 | $0.034 | 383 s |
| gpt-6-astra | 11 / 5 | 16 / 0 | $3.72 | 1112 s |

These results cover this task set. See the [ToB example configuration](rust/ip.example.yaml) for current model defaults.

<details>
<summary><b>Component-by-component verification status</b></summary>

| Area | Verified Reality |
| --- | --- |
| **Macro research end-to-end** | Verified with real models and real US data on 2026-11-11 ([record](docs/ip/acceptance-2026-11-11.md)). |
| **Evaluation suite (`ip eval`)** | The table above covers the December run. The [November 30 report](docs/ip/evals/2026-11-30-macro-models/README.md) separately records a data service outage. |
| **China macro data (NBS)** | Verified live from mainland network (2026-11-15) and from overseas via hosted API (2026-11-21, [record](docs/ip/acceptance-2026-11-21-hosted-nbs.md)); running open-source `macro-mcp` directly from an overseas host is untested. |
| **Sandbox network isolation** | Automated tests pass on hosts with `bubblewrap`; the cloud acceptance host lacked `bubblewrap`, so live acceptance is still pending. |
| **Slack integration** | One real run in a public channel via local forwarder (2026-11-16, [record](docs/ip/acceptance-2026-11-16-slack.md)); private channels and DMs untested. |
| **Ops & Testing role** | **Live** on maintainer's model relay since 2026-11-24 (read-only audit 2026-12-01, [record](docs/ip/acceptance-2026-12-01-ops.md)); 3/3 smoke eval with `gpt-6-luna` ([record](docs/ip/evals/2026-12-01-ops-smoke/README.md)). Scheduled jobs do not yet retry on upstream overload. |
| **9 additional roles** | Doc writing (2026-12-03, `gpt-6-luna`, [record](docs/ip/acceptance-2026-12-03-doc.md)) and 8 more roles (2026-12-14, `glm-5.4`, [record](docs/ip/acceptance-2026-12-14-roles.md)) each passed full delegation on synthetic material; not yet tested on live team Slack/App workflows. |
| **External engine (Codex)** | Verified once on `examples/ops-demo` from the console (2026-11-14, [record](docs/ip/acceptance-2026-11-14-codex.md)); not yet verified on a real production repository. |
| **7-step role memory** | Implemented and on by default (`memory: { enabled: false }` disables); full flow verified with real models (2026-11-15) plus 3-run rule-adherence check (2026-11-24, [record](docs/ip/evals/2026-11-24-memory-follow/README.md)). |
| **Multi-node Hub / Nodes** | [Two cloud Linux hosts](docs/ip/multi-node.md#133-双云复验) passed WSS proxy reconnection, task recovery and a cross-host model conversation. Authentication and notifications await independent review. |
| **Role-specific small models** | Endpoint hooks ready; fine-tuned weights not yet plugged in. |

</details>

## Roadmap

The [project spec](docs/ip/project-spec.md) lists outstanding release evidence. The [backlog](docs/ip/backlog.md) tracks individual tasks.

- [x] Macro research position verified end-to-end with real models & live data
- [x] Deterministic evaluation harness (`ip eval`) across all 11 positions
- [x] 7-step position memory & team context (`tcms`) enabled by default
- [x] Ops & Testing position live in production on the maintainer's relay
- [x] Native Flutter desktop & mobile apps (macOS, Windows, Linux, Android, iOS)
- [ ] Independent engineer audit of security-sensitive paths & clean-room install check
- [x] [Two-host cloud acceptance for the multi-node hub](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/pull/297)
- [ ] Role-specific fine-tuned small models benchmarked against the 16-question eval set

## Documentation

*(Design specs and acceptance logs under `docs/ip/` are currently maintained in Chinese; identifiers and API schemas are in English.)*

| Document | Description |
| --- | --- |
| [`docs/ip/user-guide.md`](docs/ip/user-guide.md) | Day-to-day guide: installation, chats, decision cards, mobile & Slack, roles, rules, FAQ |
| [`docs/ip/project-spec.md`](docs/ip/project-spec.md) | Living specification: locked decisions, honest status, release gates, open items |
| [`docs/ip/backlog.md`](docs/ip/backlog.md) | Prioritized engineering backlog |
| [`rust/README.md`](rust/README.md) | 13-crate harness architecture, WebSocket protocol, CI benchmarks, milestone ledger |
| [`docs/ip/local-runtime.md`](docs/ip/local-runtime.md) | `ip local` single-machine runtime (`PostgreSQL` + `tcms` + `ip`) |
| [`docs/ip/multi-node.md`](docs/ip/multi-node.md) | Multi-node Hub & outbound-WSS node topology specification |
| [`docs/ip/m2-spec.md`](docs/ip/m2-spec.md) & [`m2-acceptance.md`](docs/ip/m2-acceptance.md) | External channels, `/mcp` server, external coding engines, and acceptance runbook |
| [`macro-mcp/README.md`](macro-mcp/README.md) | Open-source Finance Macro Data MCP server (9 US + 4 China NBS tools, MIT) |

## Contributing

Issues and PRs in **English or Chinese** are both welcome.

- Read [`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md) before opening a PR (workflow, security-sensitive paths, local checks).
- Pick open work from [`docs/ip/backlog.md`](docs/ip/backlog.md) or issues labeled [`backlog`](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues?q=is%3Aissue+is%3Aopen+label%3Abacklog).
- Sign every commit with `git commit -s` (`Signed-off-by` is enforced by DCO).
- Report security vulnerabilities privately via [`SECURITY.md`](SECURITY.md)—never in a public issue.

<a href="https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=GgMacroFinance-dotcom/Intelligent-Position-release" alt="Contributors">
</a>

## License

Apache-2.0 — see [LICENSE](LICENSE). The [`macro-mcp/`](macro-mcp/) package is licensed under MIT — see [macro-mcp/LICENSE](macro-mcp/LICENSE).
