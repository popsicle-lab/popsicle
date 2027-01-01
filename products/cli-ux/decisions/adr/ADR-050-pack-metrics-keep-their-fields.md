# ADR-050 · `metrics packs` 的原有字段不变，内容身份放在新字段

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-65（隔离状态库，platform-refactor run 01MB8ET0TENXG6E2PSG1F6Q7B7）
> **Partially-Supersedes**: PDR-035 Consequences 里“`versions[].pack` 改为对象”一条
> **Related**: PDR-027（研发度量）· PDR-035（按内容摘要对照）

## Context

PDR-035 为了区分同名同版本的两份内容，把 `versions[].pack` 从字符串或 `null` 换成了对象，`changes[].from`、`to` 也带上了摘要。
按 0.14.1 的字段读它的工具会直接读不了。分组需要摘要，原有字段不需要为此改类型。

## Decision

1. `versions[].pack` 仍是 `名字@版本` 或 `null`；`changes[].from`、`to` 仍是 `名字@版本`；`why_not` 仍是一句话。
2. 身份放在新字段：`versions[].content` 是 `{source, name, version, digest}`，`source` 取 `fixed`、`live`、`unrecorded`，后两种没有摘要；
   `changes[]` 另有 `from_digest`、`to_digest` 与 `reason`。
3. 分组与对照的规则不变，仍按 PDR-035。命令行与网页显示版本时带摘要前 12 位。
4. 这是同一份输出里各管一件事的两个字段，不是兼容层：没有版本开关，也没有第二种格式。

## Consequences

- 旧读者不用改就能读。但 `pack` 在同一类里**不再唯一**：两份内容同名同版本时有两行，`null` 也可能有两行（仓库里的内容、当时没有记录）。
  拿 `pack` 当键的工具要改用 `content.digest` 或 `content.source`。
- PDR-035 的对象形状没有发布过，不保留。

## File Manifest

| 文件 | 改动 |
|---|---|
| `crates/cli-ux/src/metrics.rs` | 输出的字段与文字形式 |
| `crates/cli-ux/tests/metrics.rs` | 按 0.14.1 的字段与类型读取；两份内容、仓库内容、没有记录各一组 |
| `ui/src/pages/Metrics.tsx` | 读 `content` |
| `intent-coder/guides/commands.md` | 字段说明 |

## Approval

- **Status**: Accepted（要求来自协调者 2027-01-01 的收尾任务；字段名由 agent 决定）
