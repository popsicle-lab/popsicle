# PDR-010 · `popsicle guide` 与 AGENTS.md 单一来源

> **Status**: Accepted
> **Date**: 2026-12-02
> **Product**: cli-ux
> **Source-Issue**: PROJ-118（feature-spec run 01M8SMQFC16RRB9Z0J0X1DRAMY）
> **Partially-Supersedes**: ADR-019（AGENTS.md 同步范围）、ADR-017（init 写入 AGENTS.bootstrap.md）

## Context

`AGENTS.md` 会被 agent 整篇读入上下文。它已有约 380 行、超过注入上限而被截断，其中命令表、pipeline 选择表与技能目录
和 `intent-coder/skills/issue-author/guide.md`、各 `skill.yaml` 重复；仓库根的 `AGENTS.md` 与 `popsicle init` 写入的
`intent-coder/templates/AGENTS.bootstrap.md` 是两份手工副本，已经不一致。用户决定（2026-12-02）：精简 AGENTS.md，参考内容由二进制输出，模板单一来源。

## Decision

1. **`popsicle guide <commands|pipelines|skills>`**：`commands` 输出内嵌的命令参考（`intent-coder/guides/commands.md`，随二进制发布）；
   `pipelines` 由当前生效的 pipeline yaml 生成（名称、说明、阶段、各 issue 类型默认）；`skills` 由 `skill.yaml` 生成（技能、产出、输入、状态）。
2. **AGENTS.md 只留工作流规则与入口**（约 60–80 行）：必须先开 issue、pipeline 流程、会话与认领、门禁与审批、在哪查参考（`popsicle guide …`）。
3. **单一模板**：`intent-coder/templates/AGENTS.md` 是唯一模板；`popsicle init` 与项目配置同步写入 `<!-- popsicle:agents:start/end -->` 受管区块，
   区块外内容（如本仓库的开发说明）原样保留；仓库根 `AGENTS.md` 也由它生成。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `GuideServesReferenceFromBinary` | T-CU-0024 |
| 2 | `AgentsMdManagedRegionSynced` | T-CU-0024 |

## Consequences

- 改命令或技能时只需改一处；agent 上下文变短。
- 交付另开 feature-delivery，同时整理其他文档位置（golden 脚本移入 `tests/golden/`、`docs/` 收敛、过时 ROADMAP 删除）。

## Approval

- **Status**: Accepted
- **Approved by**: 用户（2026-12-02 选择「按方案做」）
- **Approval date**: 2026-12-02
