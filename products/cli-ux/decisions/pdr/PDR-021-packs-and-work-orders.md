# PDR-021 · 技能包全局管理、版本锁定与按步下发

> **Status**: Accepted
> **Partially-Superseded-By**: PDR-028（没有锁的旧 run 按开始时的阶段继续）
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-23（feature-spec run 01MB4752FGRQV21QFSVE5K5YY6）
> **Partially-Supersedes**: ADR-017（模块解压到工作目录缓存）、ADR-034 Decision 2 中 `cache/modules/intent-coder/` 一行
> **Related**: PDR-014（落盘检查）· PDR-013（团队模式）

## Context

技能与流水线随二进制内嵌，`init` 时解压到每个 workspace 的缓存。没有版本锁定：升级 popsicle 会改变进行中的 run；缓存里缺技能时，
产物落地检查当作「没有声明」跳过，astra-faber 就处在这种状态。`pipeline next` 只给指引的路径，全新的 Agent 环境里可能没有文件。
issue 建好后描述不能改，任务号要在 `--tasks` 与描述里各写一遍，列表输出是带序号的扁平键。

## Decision

### 技能包

1. **包是一个目录**：`module.yaml`（`name`、`version`，可选 `requires` 与 `default_pipelines`）、`pipelines/`、`skills/`。引擎不认识任何具体的包、技能或项目文件后缀。
2. **全局保存多版本**：`$POPSICLE_HOME/packs/<包名>/<摘要前 16 位>/`，内容不可变。摘要是全部文件的相对路径与内容的 SHA-256。
   二进制内嵌的 `intent-coder` 也按同样方式存放，用到时自动装入。
3. **选择**：issue 指定 → 项目默认 → 内嵌包。选择记在 workspace 的状态目录（`artifacts/_packs/`），不进仓库，不装进 Agent；团队模式随状态文件同步。
   议题一级的选择在议题功能里加。
4. **run 开始时锁定**包名、版本、摘要。之后安装、升级、改默认只影响新的 run。没有锁的旧 run 用当前选择。
5. **用之前核对内容**。包不在、摘要不符、`requires` 不满足、流水线用到的技能包里没有，都报错并写明修法；不再当作「没有声明产物」跳过。
6. **团队模式**同时同步包的内容。本机没有所锁定的版本时，从同步的内容装入，摘要相符才用。
7. **不能移除正在使用的版本**：被未完成的 run 锁定，或被选为默认的，拒绝移除。
8. 仓库根有 `intent-coder/module.yaml` 时（popsicle 自己的开发仓库）直接用它，锁里记为 live，不核对摘要。

### 工作单

9. `pipeline next` 给出目标（issue 标题与描述）、上游产物、可改范围与禁改路径、所需产出、检查、交付方式，以及**当前步骤指引的正文**。
   正文超过 16000 字符时给出第一节与各节标题，其余用 `popsicle pipeline read --run <run> [--skill <技能>] [--doc <文件>] [--section <标题>]` 按节取；
   模板、方法与参考文件用同一命令读。
10. 每次下发记一条遥测：run、阶段、技能、包的版本与摘要。工作单绑定工作项，不要求先建会话。

### issue

11. `popsicle issue edit <KEY>` 更正标题、描述、优先级、范围。任务关联只以关联表为准，描述不必重复任务号。
12. `issue list`、`issue show`、`doc list`、`project list` 用数组给出多条记录（`issues`、`tasks`、`runs`、`docs`、`projects`），取代 `issue_0_key` 这样的扁平键。
    迁移：把 `issue_<n>_<字段>` 改为读 `issues[n].<字段>`，其余同理。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `LockPack`、`OpenLockedPack`、`RemovePack` | T-CU-0035 |
| 2 | `DeliverStep` | T-CU-0036 |
| 3 | `EditIssue` | T-CU-0037 |

## Consequences

- 新增 `products/cli-ux/intents/pack.intent` 与三个 task。
- 交付：`crates/cli-ux`（`packs.rs`、`intent_coder_resolve.rs`、`workspace.rs`、`guide.rs`、命令与 API）、`crates/skill-runtime`、`ui/`、`intent-coder/` 的指引。
- 工作目录里原来的 `cache/modules/intent-coder/` 不再使用，可以删除。
- 读扁平键的脚本要改。团队存储协议不变。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P4；存放位置、16000 字符、直接取代扁平键由 agent 决定，项目约定不留兼容代码）
