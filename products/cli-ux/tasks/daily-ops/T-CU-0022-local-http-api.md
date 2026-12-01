---
task_id: T-CU-0022
slug: local-http-api
title: "我通过本地 HTTP API 读写工作区，结果与 CLI 一致"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer", "web-ui"]
task_type: 操作指南
decision_ref: PDR-008
last_updated: 2026-12-01
intent_kind: produce
involved_features: ["serve", "http-api", "server-client-mode", "api-spec"]
prerequisites:
  - "已 popsicle init（project.yaml 含 workspace_id）"
related_intents:
  - "cli-ux/collaboration#CollabI6LocalApiRejectsBadAuth"
  - "cli-ux/collaboration#CollabI12DaemonListensOnLoopbackOnly"
  - "cli-ux/collaboration#CollabI13ApiMatchesCli"
related_next_tasks:
  - T-CU-0019
  - T-CU-0021
fact_cite:
  - "products/cli-ux/decisions/adr/ADR-038-http-api-web-ui.md"
  - "products/cli-ux/decisions/adr/ADR-040-api-v1-contract.md"
---

# 我通过本地 HTTP API 读写工作区，结果与 CLI 一致

## 本 task 可解答

- 网页 UI 或别的程序怎么读写 popsicle 工作区，而不是去解析 CLI 输出？
- 本地 daemon 会不会被网页里的恶意脚本调用？
- 通过 API 建的 issue、完成的阶段，CLI 看到的是一样的吗？
- 团队服务端实现同一套 API 时，怎么证明行为一致？

## 前提与限制

**你需要先**：已 `popsicle init`（见 T-CU-0020）。

**本 task 受以下限制**：

- daemon 只监听 `127.0.0.1`；每次启动生成新令牌，请求必须带令牌，`Origin` 与 `Host` 必须是本机地址（ADR-040）
- API 与 CLI 走同一个命令分发，响应字段与 CLI `--format json` 相同；错误带 `status`、`message`、`next`
- 不提供 agent-runtime 的远程派发类端点（PDR-003）

## 完成路径

1. **启动 daemon**：`popsicle serve [--port <p>]`——监听 `127.0.0.1`，把地址、令牌与进程号写进 `$POPSICLE_HOME/daemon.json`（仅当前用户可读；一台机器一个 daemon，服务所有已注册项目，请求头 `Popsicle-Project` 选项目）。
2. **打开网页**：`popsicle ui`——复用或启动 daemon，用带令牌的地址打开浏览器（令牌在 URL 片段里，载入后移入 `sessionStorage` 并清除）。
3. **程序调用**：读 `daemon.json` 的 `url` 与 `token`，带 `Authorization: Bearer <token>` 调用 `/v1/...`；变更事件订阅 `/v1/ws?token=<token>`。
4. **CLI 走 daemon**：`popsicle --server <url> <命令>`（令牌取 `POPSICLE_TOKEN` 或本机 `daemon.json`）——输出与直连模式相同。
5. **验证实现一致**：`cargo test -p api-spec`（或把 `POPSICLE_API_URL`、`POPSICLE_API_TOKEN` 指向任意实现运行一致性测试）。

## 可观察的成功标志

一致性测试对本地 daemon 全部通过；缺令牌、非本机 `Origin` 或 `Host` 的请求返回 401/403 且不改动状态；同一操作经 API 与经 CLI 后 `issue list`、`pipeline status` 结果相同。

形式化定义：见 `collaboration.intent#CollabI6LocalApiRejectsBadAuth`、`#CollabI12DaemonListensOnLoopbackOnly`、`#CollabI13ApiMatchesCli` 与 ADR-040 §Decision。

## Related Next Tasks

- **[T-CU-0019 - 同机多会话并行推进 Issue](T-CU-0019-parallel-sessions-issue.md)** —— 网页上查看会话与认领
- **[T-CU-0021 - 项目进度上下文](T-CU-0021-progress-context.md)** —— `GET /v1/context` 是同一份进度

## 反向引用

- `ADR-038-http-api-web-ui.md` § Decision 1–7
- `ADR-040-api-v1-contract.md`

## Charter Compliance

- [x] frontmatter 8 个必填字段齐全
- [x] 文件长度 ≤ 250 行
- [x] title 是完整人话句子
- [x] 「本 task 可解答」有 3-5 个用户原话问句
- [x] 完成路径无「如果……则……」分支
- [x] Related Next Tasks ≥ 1 个

`Decision-Ref: PDR-008`
