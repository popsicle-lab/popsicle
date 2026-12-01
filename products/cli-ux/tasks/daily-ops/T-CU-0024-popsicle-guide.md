---
task_id: T-CU-0024
slug: popsicle-guide
title: "我用 popsicle guide 查命令、pipeline 与技能目录"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-010
last_updated: 2026-12-02
last_verified: 2026-12-02
intent_kind: produce
involved_features: ["guide", "AGENTS.md", "intent-coder"]
prerequisites:
  - "已安装 popsicle CLI"
limits:
  - "参考内容来自当前生效的 intent-coder（仓库内 intent-coder/ 优先于二进制内嵌）"
related_intents:
  - "cli-ux/acceptance#GuideServesReferenceFromBinary"
  - "cli-ux/acceptance#AgentsMdManagedRegionSynced"
related_next_tasks:
  - T-CU-0002
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-010-guide-and-agents-md.md"
---

# 我用 popsicle guide 查命令、pipeline 与技能目录

## 本 task 可解答

- "完整命令表在哪看？"
- "该用哪个 pipeline？"
- "AGENTS.md 哪部分会被 popsicle 改写，我自己加的内容会丢吗？"

## 前提与限制

`AGENTS.md` 只写工作流规则与入口；完整参考由二进制输出，因此总与当前版本一致。

## 完成路径

1. `popsicle guide commands`：全部命令、参数与说明（含已移除 / 暂缓的命令及替代做法）。
2. `popsicle guide pipelines`：每个 pipeline 的用途、阶段与 issue 类型默认值；选择规则见 `intent-coder/skills/issue-author/guide.md`。
3. `popsicle guide skills`：每个技能的产出文档、输入与状态。
4. 三者都支持 `--format json`。
5. `AGENTS.md` 中 `<!-- popsicle:agents:start -->` 到 `<!-- popsicle:agents:end -->` 之间由 popsicle 维护（`init` 与项目配置同步时整体替换）；区块之外写自己的内容，不会被改动。

## 可观察的成功标志

- 三个 guide 子命令输出非空，`pipelines` 与 `skills` 的条目数等于生效的 yaml 数。
- 修改项目配置后，`AGENTS.md` 受管区块更新、区块外内容不变。

形式化定义：[`acceptance.intent#GuideServesReferenceFromBinary`](../../intents/acceptance.intent)、[`acceptance.intent#AgentsMdManagedRegionSynced`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0002 - 创建 issue 并启动 run](T-CU-0002-create-issue-start-run.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
