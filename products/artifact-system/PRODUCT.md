# Product: artifact-system

> **Layer**: L2（用户可见行为）
> **Audience**: PM、销售、客户成功、AI Copilot
> **Status**: cutover-done
> **Last-Updated**: 2026-12-01
> **Last-Decision-Ref**: PDR-002（移除上下文装配、条目抽取、WorkItem 改名）

## 一行用途

Document 实体（frontmatter + body 往返、修订链）+ 文档 Guard —— popsicle 阶段文档与 `doc check` 的引擎。

## 用户视角的入口

- 文档制品生命周期：`Document` frontmatter + body 往返、revision 链、active/final 状态。
- 文档校验：`has_sections` / `checklist_complete` 纯文档 guard，以及 `upstream_approved` 注入端口。

## Tasks Catalog

- [Onboarding](tasks/onboarding/) — T-AS-0001
- [Daily-Ops](tasks/daily-ops/) — T-AS-0002、T-AS-0003
- [Troubleshooting](tasks/troubleshooting/) — T-AS-0005
- Admin、Lifecycle — 无

详见 [`tasks/README.md`](tasks/README.md)。

## Intents Catalog

- [`intents/acceptance.intent`](intents/acceptance.intent) — 验收契约（2 intent，Z3 verified）
- [`intents/invariants.intent`](intents/invariants.intent) — product 自然律（1 invariant `EvaluateGuard` + safety `UnknownGuardIsInvalid`，Z3 verified 2026-06-09）
- [`intents/contracts.intent`](intents/contracts.intent) — 模块 API 契约（2 goal，0 VC）

## Committed Roadmap

- 无。范围见 PDR-002 Decision 4：`Document` 往返与修订链、纯文档 guard。

## Open Questions

- 无。

> 修订本文件遵循 [`docs/CHARTER.md`](../../docs/CHARTER.md) 第 3 条铁律：必须引用 Decision ID。
