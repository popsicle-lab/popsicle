# ADR-053 · 0.15 版本线：红灯要有失败来源，团队的客户端一起升级

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-68（隔离状态库，platform-refactor run 01MB8GR62JB3M6FKYJN9QNVHQ5）
> **Related**: ADR-045（技能包版本规则）· ADR-046（0.14 版本线）· ADR-049（intent-lang 升级次序）· ADR-050（指标字段）· PDR-031 到 PDR-036

## Context

0.14.1 之后有两批改动：网页改版（PDR-031、ADR-047），以及交付状态、证据适用性、红灯判定、产品地图、技能包对照与回放（PDR-032 到 PDR-036）。
红灯的判定变严、几个输出多了取值，不是补丁。`storage::schema_version()` 仍是 `dd905d04aaec1755`，HTTP 端点只增不减。

0.14.1 与 0.15.0 读写同一份状态时实测：

| 谁写、谁读 | 结果 |
|---|---|
| 0.14.1 写，0.15.0 读 | 都读得懂；0.14.1 判过的红灯按当时记下的子句转绿 |
| 0.15.0 写，0.14.1 读 | 命令不报错，但 0.14.1 不认识新的子句状态（`violated`、`broken`），**整份子句记录被它略过**，产品地图退回更早的结论：最近一次明明违反，它仍显示成立 |

## Decision

1. 这次发布是 0.15.0。团队存储契约没变，`popsicle-team` 0.2.0 不用升级；但共用一个 workspace 的机器要**一起升级客户端**，原因见上表第二行。
2. 先有写得出 `failure` 的 intent-lang 正式版，再发布 popsicle。到那时把它写进 `packaging/intent-lang-pin.toml` 并同步 `intent-coder/vendor/intent-lang/`（ADR-049）；在那之前固定版本不动，也不写候选的路径。
3. 技能包的内容变了，版本从 0.10.0 升到 0.11.0（ADR-045 第 5 条）。正式版到位后技能原文还会再变一次，仍在 0.11.0 之内：它还没有发布过。

## Alternatives

- **叫 0.14.2**：不要。红灯变严会让只装旧版 intent-lang 的项目过不了 `red`，升级的人要先知道。
- **新状态沿用旧名字 `failed`，让 0.14.1 也读得懂**：不要。旧名字分不出违反与测试没跑成，正是这次要去掉的。

## Consequences

升级的人要知道：

- **red 阶段**：只装 intent-lang 0.6.0 过不去，提示换新版重跑。已有的红灯记录不改写、不追认。占位实现要正常返回，不能抛异常。
- **旧验收报告**：照常读；其中的 `failed` 显示“没过，报告没写原因”，不算红灯，也不算通过。
- **产品地图**：多了 `held_before`（曾经成立），`holds` 只表示在现在的内容上成立；按 `holds` 统计的工具，数会变小。
- **`next`**：成员都关闭的议题会继续出现，直到交付完成；推送与开 PR 标有 `outward`。不用 PR 的项目把 `workflow.delivery` 设成 `push` 或 `local`。
- **`metrics packs`**：原有字段不变，`pack` 不再唯一，内容身份在 `content`（ADR-050）。
- **技能包**：进行中的 run 仍用开始时锁定的内容。升级后运行 `popsicle admin sync-project-config`，让 `AGENTS.md` 得到新的约定。

## File Manifest

| 文件 | 改动 |
|---|---|
| `crates/cli-ux/Cargo.toml`、`Cargo.lock` | 0.15.0 |
| `intent-coder/module.yaml` | 0.11.0 |
| `docs/web-ui.md`、`docs/web-ui.zh-CN.md`、`docs/images/`、`README.md`、`README.zh-CN.md` | 导览与截图 |

## Approval

- **Status**: Accepted（主人 2027-01-01 授权本地收尾；版本号由协调者建议，升级次序由 agent 依据实测决定；发布另行批准）
