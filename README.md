# Popsicle

> **Intent-Driven Development（IDD）** 的 spec-and-verify 运行时：把产品任务图、形式化 intent、
> pipeline 阶段文档和代码绑在一起，让人和多个 AI agent 按同一套规则并行协作。

[![CI](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml/badge.svg)](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

---

## 这是什么

Popsicle 是 [intent-coder](intent-coder/README.md) 技能包的运行时。一次改动的完整路径是：

**Issue → Pipeline run → 每个阶段一份文档（`doc check` 校验）→ 机器门禁（测试、Z3 intent 校验）→ 晋升**

- `products/<product>/` 下维护活文档：任务图 `tasks/`、形式化契约 `intents/*.intent`（[intent-lang](https://github.com/popsicle-lab/intent-lang) + Z3）、`PRODUCT.md` / `ARCHITECTURE.md`、决策记录 `decisions/`。
- 规约类 pipeline 改需求，交付类 pipeline 改代码，且交付 pipeline 不能改 `.intent`——需求和实现不会悄悄偏离。
- 阶段门禁由引擎真正执行（`make check`、`intent check` 等），任何审批模式都不能跳过。
- 多个 agent 可以同时工作：每个 agent 一个会话、每个 issue 一个 worktree，阶段先认领再完成。

## 安装

**macOS / Linux**：

```bash
curl -fsSL https://raw.githubusercontent.com/popsicle-lab/popsicle/main/scripts/install.sh | bash
```

下载最新 Release 中本平台的 `popsicle`（网页 UI 与 intent-coder 都在二进制里）和固定版本的 `intent`，校验 sha256 后装到 `~/.local/bin`；`--version vX.Y.Z` 指定版本，`--prefix` 改目录。Windows 从 [Releases](https://github.com/popsicle-lab/popsicle/releases) 下载 zip。

**从源码**：在仓库里 `scripts/install.sh --from-source`（需要 Rust；有 npm 时一并构建网页 UI）。

需求校验依赖 `intent`（intent-lang）：安装脚本会装好 [`packaging/intent-lang-pin.toml`](packaging/intent-lang-pin.toml) 固定的版本；只装它用 `scripts/install.sh --intent-only`。

## 快速开始

```bash
cd my-repo
popsicle init                                   # 写 .popsicle/project.yaml（含 workspace_id）
popsicle doctor --format json

popsicle issue create --type technical --title "加一个导出命令" --product cli-ux \
  --pipeline feature-delivery --tasks T-CU-0014 --description "实现 T-CU-0014" --format json
popsicle issue start PROJ-1 --format json       # 返回 run_id
popsicle pipeline next --run <run_id>           # 当前阶段、技能、门禁、上下文

popsicle doc create shadow-implementer --title "实施记录" --run <run_id>
popsicle doc check <doc_id>
popsicle pipeline stage complete implement --run <run_id>

popsicle issue close PROJ-1
popsicle context                                # 项目进度（进行中、最近关闭、遗留项）
```

选 pipeline 先读 [`intent-coder/skills/issue-author/guide.md`](intent-coder/skills/issue-author/guide.md)；`popsicle guide pipelines` 列出全部模板与阶段，`popsicle guide commands` 是完整命令参考，`popsicle guide skills` 是技能目录。内置模板：
`feature-spec` · `feature-arch-spec` · `feature-delivery` · `fix-regression` · `platform-refactor` · `arch-decision` ·
`doc-retro-spec` · `doc-sync-weekly` · `product-greenfield-spec`，以及迁移 legacy 系统用的 `migration-bootstrap` ·
`migration-slice-spec` · `migration-slice-delivery` · `migration-preserve`。agent 的工作流规则见 [`AGENTS.md`](AGENTS.md)。

## 并行协作

状态不在仓库里：`.popsicle/` 只有 `project.yaml`，其余都在 `~/.popsicle/workspaces/<workspace_id>/`（SQLite WAL，
每个命令一个事务）。同一个仓库的所有 checkout 和 worktree 共享这份状态。

```bash
popsicle session start --label agent-a          # export POPSICLE_SESSION=<id>
popsicle issue start PROJ-7 --worktree          # ../<repo>.wt/PROJ-7，分支 idd/PROJ-7
popsicle pipeline claim --run <run_id> --stage implement
popsicle run note --run <run_id> "做到哪了"      # 租约过期后别的会话能接手
```

- **认领**：别的会话持有未过期的认领时，`stage complete` 会被拒绝；租约默认 30 分钟，每个命令自动续期。
- **写入范围**：`issue create --scope 'crates/foo/**'`；`issue start` 发现与其他活跃 run 的范围或 task 重叠时告警（可配置为拒绝）。
- **晋升顺序**：标了 `promotes: true` 的阶段完成时记下 product 的 pinned commit；落后的 worktree 到晋升阶段会收到 `rebase_required`，rebase 后引擎重跑 spec 检查再放行。

### 多台机器（团队模式）

同一个 workspace 要在两台机器上同时推进时（比如 Mac 和开发机），接入团队服务端
[`popsicle-team`](https://github.com/popsicle-lab/popsicle-team)（私有）：

```bash
ssh -C -N -L 4200:127.0.0.1:4200 dev@<开发机>    # 服务端只监听 127.0.0.1；-C 压缩
popsicle team connect http://127.0.0.1:4200 --token <令牌>
popsicle team status
```

- 引擎仍在本机跑：门禁、guard、边界检查都在你执行命令的 checkout 里执行，结果直接作为证据。
- 状态库在服务端（远程事务，编号跨机器不撞）；阶段文档和证据每条命令前后自动同步，两边都改过的文件报
  `sync-conflict`，用 `popsicle team resolve <path> --keep mine|theirs` 解决。
- 服务端连不上就报错（`team-unreachable`），不离线排队。存储 API 见 `crates/api-spec/store.yaml`。

## 网页 UI 与 HTTP API

```bash
popsicle ui                                     # 复用或启动本地 daemon，并在浏览器打开
popsicle serve [--port 4100]                    # 只启动 daemon
popsicle --server http://127.0.0.1:4100 issue list   # 任意命令经 HTTP 执行
```

- 网页 UI：总览（进行中 run、最近关闭、遗留项、最近验收）、Issues、Pipeline 与阶段文档、Products（task / intent / 关系图）、工作流帮助、活跃会话与观测、设置；数据变化经 `/v1/ws` 实时刷新。
- daemon 只监听 `127.0.0.1`，每次启动生成新令牌（`~/.popsicle/daemon.json`），请求必须带 `Authorization: Bearer` 且 `Host`/`Origin` 为本机。
- 每个请求都转成 CLI 的同一条命令执行，响应就是 `--format json` 的输出，API 与 CLI 不会不一致。
- 端点定义在 [`crates/api-spec/openapi.yaml`](crates/api-spec/openapi.yaml)；`cargo test -p api-spec` 的一致性测试可以指向任意实现（设置 `POPSICLE_API_URL` / `POPSICLE_API_TOKEN`）。
- 远程服务器上运行时，用 `ssh -N -L 4100:127.0.0.1:4100 <host>` 转发（本地端口须与 daemon 端口一致）。

## 架构

```mermaid
flowchart LR
  CLI["cli-ux<br/>popsicle CLI · HTTP API · 网页 UI"] --> SR["skill-runtime<br/>pipeline 引擎"]
  CLI --> ST["storage<br/>SQLite 状态库"]
  CLI --> TE["telemetry<br/>Agent 观测"]
  SR --> AS["artifact-system<br/>文档与 guard"]
  AS --> ST
  SPEC["api-spec<br/>OpenAPI + 一致性测试"] -.-> CLI
```

| Crate | 职责 |
|---|---|
| [`cli-ux`](crates/cli-ux/) | `popsicle` 二进制：命令、门禁、会话与认领、worktree、`serve` / `--server`、内嵌网页 UI 与 intent-coder |
| [`skill-runtime`](crates/skill-runtime/) | skill / pipeline 加载、阶段状态机、run 会话 |
| [`artifact-system`](crates/artifact-system/) | 阶段文档的 frontmatter 往返与 guard（`doc check`） |
| [`storage`](crates/storage/) | 状态库（行级事务、WAL）与工作目录解析 |
| [`telemetry`](crates/telemetry/) | Agent 观测 span（存在状态库里）与 OTLP 导出 |
| [`api-spec`](crates/api-spec/) | HTTP API v1 的 OpenAPI 与黑盒一致性测试 |

每个 crate 在 [`products/`](products/) 下有对应的活文档（PRODUCT、ARCHITECTURE、tasks、intents、决策记录）。

## 开发

```bash
cargo build -p cli-ux            # ./target/debug/popsicle
make check                       # fmt + clippy + test（-Dwarnings，CI 相同）
make golden                      # golden 基线脚本（tests/golden/）
make intent                      # products/ 的 Z3 intent 校验
make build-ui                    # 网页 UI 构建并内嵌
make ui-dev                      # Vite 开发服务器（代理到 popsicle serve --port 4100）
make install-hooks               # pre-commit
```

本仓库用 popsicle 开发自己：任何改动先开 issue、走 pipeline，见 [`CONTRIBUTING.md`](CONTRIBUTING.md) 与 [`AGENTS.md`](AGENTS.md)。
发布：推 `v*` tag，[`release.yml`](.github/workflows/release.yml) 构建 4 个平台的二进制归档（各带 `.sha256`）。

## 相关项目

| 项目 | 关系 |
|---|---|
| [intent-coder](intent-coder/README.md) | 内置技能包：PRD、辩论、RFC/ADR、intent、实施、验收、活文档 |
| [intent-lang](https://github.com/popsicle-lab/intent-lang) | `.intent` DSL 与 Z3 校验 |

## 许可证

MIT，见 [`LICENSE`](LICENSE)。
