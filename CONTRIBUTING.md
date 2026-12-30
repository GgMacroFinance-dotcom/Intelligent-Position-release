# Contributing to OpenIP

Thank you for taking the time to contribute. **OpenIP (`intelligent-position`)** is in active early development—interfaces and internal layouts are still evolving. Reading this guide first will help you save time and land PRs smoothly.

## Where to Start

- Project overview and honest verification status: [`README.md`](README.md) ([中文](README.zh-CN.md)).
- Prioritized open work: [`docs/ip/backlog.md`](docs/ip/backlog.md) (each item maps to an issue labeled `backlog`).
- Living architecture & locked decisions: [`docs/ip/project-spec.md`](docs/ip/project-spec.md).
- Rust harness architecture, local checks, coding conventions, and security-sensitive paths: [`rust/README.md`](rust/README.md), [`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md).
- Native desktop & mobile clients (Flutter): [`apps/flutter/README.md`](apps/flutter/README.md).
- Open-source macroeconomic MCP tools (Node.js, MIT): [`macro-mcp/README.md`](macro-mcp/README.md).

## Issues and Proposals

- **Bug reports & docs fixes:** Open an issue using the Bug Report template. Include the version or commit SHA, OS, relevant config excerpts (**strip all secrets**), steps taken, actual behavior, and expected behavior.
- **Features & design changes:** Open an issue with the Feature Request template before writing a large PR. Priorities are sequenced in the backlog; changes that conflict with current milestones may be deferred.
- **Security vulnerabilities:** **Never** open a public issue—see [`SECURITY.md`](SECURITY.md).

## Opening a Pull Request

1. Check the backlog and open PRs first to avoid duplicate work. Comment on the corresponding issue before picking up a backlog item (or open one if none exists).
2. Branch off `main`. Keep each PR focused on **one small, reviewable change**.
3. Run the relevant local checks before pushing:
   - **`rust/`**:
     ```sh
     cargo fmt --all --check
     cargo clippy --all-targets --locked
     cargo test --locked
     ```
   - **`apps/flutter/`**:
     ```sh
     dart format --output=none --set-exit-if-changed .
     flutter analyze --fatal-infos
     flutter test
     ```
   - **`macro-mcp/`**:
     ```sh
     npm test
     ```
4. Fill out all four sections of the PR template: what changed, whether security-sensitive paths were touched, how it was verified, and what remains unverified.
5. Maintainers merge PRs once CI passes. Check the [sensitive path list](rust/CONTRIBUTING.md#流程) for every PR, including changes to Flutter, packaging and deployment. Identify the affected categories, files and boundaries in the PR. Sensitive changes require independent code review by an engineer before merging.

## Non-Negotiable Rules

- **Be strictly honest about verification.** Never describe something as "live" or "verified" unless it ran against real models and real environments. If you tested with mock models, fake Slack, or fake Codex, state that explicitly.
- **Never commit secrets.** Do not place API keys, tokens, passwords, or private keys in code, sample configs, PRs, issues, or logs. Secrets belong strictly in environment variables.
- **License-compatible dependencies only** (Apache-2.0, MIT, BSD, etc.). Allowed licenses are enforced in CI via [`rust/deny.toml`](rust/deny.toml).
- **No unclear provenance or incompatible code.** Referencing ideas from other open-source projects is fine—cite them clearly in your PR; if porting code, preserve original license notices.
- **Performance is a feature.** New hot paths should include a benchmark gate in `ip bench`.
- **Language conventions:** Issues and PRs in **English or Chinese** are both welcome. Code identifiers are in English; internal code comments and design specs under `docs/ip/` are currently maintained in Chinese.

## Licensing & DCO Sign-Off

- `rust/`, `apps/flutter/`, `homepage/`, and docs are licensed under **Apache-2.0** ([LICENSE](LICENSE)); `macro-mcp/` is licensed under **MIT** ([macro-mcp/LICENSE](macro-mcp/LICENSE)). Contributions follow the license of the directory they modify.
- We use the [Developer Certificate of Origin (DCO)](https://developercertificate.org/) instead of a CLA. Sign every commit with `git commit -s` to append a `Signed-off-by` line. The `dco` CI check enforces this on every non-merge commit in a PR (to retroactively sign existing commits, run `git rebase --signoff <base-branch>`).

## Code of Conduct

All participation in this project is governed by our [Code of Conduct](CODE_OF_CONDUCT.md).

---

<details>
<summary><b>中文版（参与贡献）</b></summary>

### 参与贡献

谢谢你愿意花时间。OpenIP（`intelligent-position`）还在早期，接口和结构都可能变。动手之前先看这一页，可以少走弯路。

#### 先看哪里

- 这是什么、现在真实做到哪一步：[`README.zh-CN.md`](README.zh-CN.md)（[English](README.md)）。
- 还没做完的事，按建议的先后排好了：[`docs/ip/backlog.md`](docs/ip/backlog.md)；每条对应一个带 `backlog` 标签的 issue。
- 已经敲定的决定：[`docs/ip/project-spec.md`](docs/ip/project-spec.md)。
- harness 的结构、本地检查、编码约定、敏感路径清单：[`rust/README.md`](rust/README.md)、[`rust/CONTRIBUTING.md`](rust/CONTRIBUTING.md)。
- 桌面与手机端 App（Flutter）：[`apps/flutter/README.md`](apps/flutter/README.md)。
- 宏观数据工具（Node.js，MIT）：[`macro-mcp/README.md`](macro-mcp/README.md)。

#### 提问题和建议

- 发现 bug、文档写错了、照 README 跑不起来：开 issue，用“问题报告”模板。请写清楚版本或提交号、系统、配置里相关的部分（**去掉密钥**）、你做了什么、看到了什么、本来以为会怎样。
- 想加功能或改设计：先开 issue 说想法，用“功能建议”模板，不要直接提一个大 PR。项目有既定的先后顺序（见 backlog），和它冲突的改动可能暂时不收。
- 安全问题不要开公开的 issue，见 [`SECURITY.md`](SECURITY.md)。

#### 提 PR

1. 先看 backlog 和开放的 PR，同一件事不要做两遍。要接 backlog 里的某一条，先在对应的 issue 里说一声；没有 issue 就开一个。
2. 从 `main` 拉分支。一个 PR 只做一件事，尽量小。
3. 提交前按改动目录跑本地检查：
   - 改 `rust/` 下代码的，在 `rust/` 目录跑：
     ```sh
     cargo fmt --all --check
     cargo clippy --all-targets --locked
     cargo test --locked
     ```
   - 改 `apps/flutter/` 下代码的，在 `apps/flutter/` 目录跑：
     ```sh
     dart format --output=none --set-exit-if-changed .
     flutter analyze --fatal-infos
     flutter test
     ```
   - 改 `macro-mcp/` 的，在该目录跑 `npm test`。
4. PR 描述按模板写四段：做了什么、有没有动到敏感路径、怎么验证的、哪些还没验。
5. CI 通过后由维护者合并。每个 PR 都对照[敏感路径清单](rust/CONTRIBUTING.md#流程)，包括 Flutter、打包和部署改动。涉及敏感路径时写明类别、文件和需要复核的边界，合并前要有工程师独立读过代码。

#### 几条硬规矩

- **照实写验证情况。** 没在真实环境跑过的东西，不要写“已上线”“已验证”。用假模型、假 Slack、假 Codex 测的，写明是假的。
- **密钥不进仓库。** 不要把 API key、令牌、密码写进代码、配置示例、PR、issue 或日志片段。密钥只放环境变量。
- **依赖的许可证要和 Apache-2.0 兼容**（MIT、Apache-2.0、BSD 等）。允许的清单在 `rust/deny.toml`，CI 会检查。
- **不要贴来源不明或许可证不兼容的代码。** 参考了别的开源项目的设计可以，在 PR 里写明参考了什么；移植了代码要保留原许可声明。
- **性能是功能的一部分。** 新增的热路径要在 `ip bench` 里有基准。
- 中英文 Issue 和 PR 均欢迎；代码标识符用英文，内部代码注释与 `docs/ip/` 设计文档目前以中文维护。

#### 许可和签名

- `rust/`、`apps/flutter/`、`homepage/` 和文档以 Apache-2.0 发布，`macro-mcp/` 以 MIT 发布。你提交的内容按所在目录的许可证发布。
- 用 DCO（[Developer Certificate of Origin](https://developercertificate.org/)）确认你有权提交这些内容：每个提交用 `git commit -s` 加上 `Signed-off-by` 一行。不需要签 CLA。CI 的 `dco` 工作流会检查 PR 里每个非合并提交都有这一行，缺了就不通过；补签用 `git rebase --signoff <目标分支>`。

#### 行为准则

参与这个项目要遵守[行为准则](CODE_OF_CONDUCT.md)。

</details>
