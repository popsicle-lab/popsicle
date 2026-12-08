# PDR-014 · 阶段完成只认引擎能检查的判据

> **Status**: Accepted
> **Date**: 2026-12-08
> **Product**: cli-ux
> **Source-Issue**: PROJ-4（feature-spec run 01M9AZ2946GF0TQW60F1M5X8K7）

## Context

robot 仓库用低能力模型从零交付（popsicle 0.10.2，单个 agent，无人参与阶段内交互）的反馈：agent 把「命令返回 ok」当作完成标准。
引擎检查的部分（阶段文档章节、清单、单元测试）都做了；引擎不检查的部分被省略或伪造——RFC 只留在 `artifacts/<run>/`，
没落到 `products/`；清单里「已向用户展示」由 agent 自己勾选；质量分 92/100 没有依据；debate 暂停点写着「用户输入（合成）」。

核对 0.11.3 的实现：

- 技能 `skill.yaml` 里的 `hooks`（`post_complete` 落盘指引、`on_complete`）引擎从不读取，提示也从不打印；产物要落到哪里只写在
  `artifacts[].description` 与 hooks 的自然语言里。
- prd-writer、rfc-writer 与三条 pipeline 要求「质量评分 ≥ 90」；telemetry guide 写的是「不再有自评分」，生成的 AGENTS.md 区块
  却要求上报已删除、会报错的 `popsicle.run.score`。
- delegate-dangerous 的说明只讲「代批非危险阶段的完成」，没讲能否代替用户回答暂停点。

用户决定（2026-12-08）：只做不增加 agent 交互的两件事——引擎检查落盘产物，删掉只能自证的判据并改写相关文字。
危险阶段确认方式、暂停点引擎化、`issue start` 前置检查、scope 按 diff 检查不在本 PDR。

## Decision

1. **技能声明落盘位置**：`skill.yaml` 的 `artifacts[]` 可写 `lands_at`（一个或多个仓库相对路径模式，`{product}` 为 issue 的产品，
   `*` 不跨目录、`**` 跨目录）。只给交付后必须进入 `products/`（或仓库级 `docs/decisions/`）的产物声明：
   prd-writer 的 PDR、rfc-writer 的 RFC、adr-writer 的 ADR。草稿类产物（debate 输出、intent 种子）不声明。
2. **`stage complete` 核对落盘**：本阶段每个技能的每个 `lands_at` 产物，必须有一个匹配路径的文件是本 run 新增或改动的
   （与边界检查同一口径：未提交改动、未跟踪文件、自 `base_sha` 以来不属于其他 run 的提交）。不满足时拒绝完成，
   错误写明技能、产物、路径模式与修法。run 没有 git 基线时退化为「存在匹配的文件」。
   以「本 run 改动」而非 frontmatter 字段回链：本仓库的 RFC / PDR 用引用块头部而非 YAML frontmatter，
   要求新字段会让 agent 多做一步，而 git 已经能回答「这个文件是不是本 run 写的」。
3. **前置可见**：`pipeline next` 在技能的模板清单里给出每个产物的 `lands_at`，agent 开工时就知道必交物与路径。
4. **删除 `hooks`**：所有技能的 `hooks` 段删除；其中必做项由 `lands_at` 承担，建议性步骤移入各技能 guide。
5. **只留可机器检查的判据**：技能删除自评质量分（评分维度保留为写作要点，不打分）与「已向用户展示…」类只能自勾的清单项；
   pipeline 说明去掉「质量评分 ≥ 90 才放行」。
6. **代拟输入须标注**：product-debate 等暂停点有人时停下等回复；无人值守（delegate 模式）时允许 agent 代拟，但代拟内容逐条标
   「模拟输入」，下游文档继承该标注，run 结束时汇总给用户复核。
7. **AGENTS.md 区块**：删除 `popsicle.run.score`；写明 delegate-dangerous 只代批非危险阶段的完成，不代替用户提供输入、确认或暂停点回复；
   加「遇阻处理」：门禁失败、入口拒绝、写入冲突时先报告原因与修法，不另开 issue 顶替、不改 `.popsicle/project.yaml` 绕过。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `StageCompleteRequiresLandedArtifacts` | T-CU-0026 |

Decision 4–7 是技能与模板文字，没有可形式化的运行时行为，不建 intent；由交付 run 的 diff 与 `make check` 中的 guide / 模板测试核对。

## Consequences

- 新增 `products/cli-ux/tasks/daily-ops/T-CU-0026-stage-complete-landed-artifacts.md`；`tasks/README.md`、`PRODUCT.md` 增一行。
- `products/cli-ux/intents/acceptance.intent` 新增 `StageCompleteRequiresLandedArtifacts` 与 example；`contracts.intent` 的 goal `realized_by` 增加它。
- 交付另开 feature-delivery：`crates/skill-runtime`（`SkillArtifact.lands_at`）、`crates/cli-ux`（stage complete 核对、`pipeline next` 输出）、
  `intent-coder/skills/*/skill.yaml` 与 guide、`intent-coder/pipelines/*.yaml`、`intent-coder/templates/AGENTS.md`、`README.md` / `bootstrap.md`。
- 已有 run 中 prd / rfc / adr 阶段若没有把产物写进 `products/`，升级后在 `stage complete` 被拒，按错误提示补落盘即可。

## Approval

- **Status**: Accepted
- **Approved by**: 用户（2026-12-08，选择「改 1、5」并「按你的建议走」）
- **Approval date**: 2026-12-08
- **Note**: 讨论时提出用 frontmatter `source_artifact` 回链；起草本 PDR 时改为「本 run 改动」（Decision 2 说明理由），需在交付前向用户说明。
