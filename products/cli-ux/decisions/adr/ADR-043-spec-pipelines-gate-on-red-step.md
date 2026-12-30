# ADR-043 · 规约流水线以红灯一步 `accept-red` 为门禁

> **Status**: Accepted
> **Partially-Superseded-By**: PDR-022（红灯移到交付流水线，由引擎按子句判定）
> **Date**: 2026-12-07
> **Product**: cli-ux
> **Source-Issue**: PROJ-1（platform-refactor run 01M967367GM3RH2RWFBWM092PJ）
> **Related**: intent-lang 0.4.0 `intent accept run --expect fail`；`intent-coder/guides/commands.md` § Named checks

## Context

规约 run 写好 intent 之后，生成的验收测试在实现之前应当全部失败；已经通过的测试要么说明功能早已存在，要么说明新子句没有约束到任何新行为。
过去没有这一步：规约与实现的先后关系只靠纪律。intent-lang 0.4 提供了判定：`intent accept run --expect fail` 在至少跑了一个生成的测试且没有一个通过时
`gate.verdict = pass`，否则 `fail` 并列出 `gate.unexpected_passes`。命名检查是通用机制，项目在 `.popsicle/project.yaml` 绑定命令，未绑定即门禁失败。

备选：把红灯判定写进引擎（引擎自己调 `intent`）——否决，各项目的验收命令差别很大（Dagger、容器、按改动选范围），这正是命名检查存在的理由；
只在文档里建议——否决，写在指南里的步骤不产生行为。

## Decision

1. `feature-spec`、`feature-arch-spec`、`product-greenfield-spec`、`migration-slice-spec` 的 `intent-check` 阶段增加 `- check: accept-red`。
2. `migration-preserve`、`doc-retro-spec`、`migration-bootstrap` 不加：这三条流水线面对的行为已经存在。
3. 项目把 `accept-red` 绑定到带 `--expect fail` 的验收命令，建议 `assert: {field: gate.verdict, op: "==", value: pass}`；没有验收绑定的项目写 `skip` 与理由。
4. 本仓库 `checks.accept-red` 为 skip（需求还没有验收绑定）。
5. `intent-coder/vendor/intent-lang` 的技能同步到 intent-lang 0.4.0。

## File Manifest

| Path | Change |
|---|---|
| `intent-coder/pipelines/{feature-spec,feature-arch-spec,product-greenfield-spec,migration-slice-spec}.pipeline.yaml` | `intent-check` 增加 `accept-red` |
| `intent-coder/guides/commands.md` | 绑定示例与适用的流水线 |
| `intent-coder/skills/intent-spec-writer/guide.md` | 红灯一步失败时怎么处理 |
| `intent-coder/vendor/intent-lang/` | 技能与版本行 0.4.0 |
| `.popsicle/project.yaml` | `accept-red: {skip: …}` |

## Consequences

- 已 init 的项目升级后，四条规约流水线的 `intent-check` 在绑定或 skip `accept-red` 之前会失败；`doctor` 的 `checks_unbound` 列出它。
- 规约边界禁止改 `*.intent.bind.toml`，全新的 intent 在规约 run 里没有绑定、生成不出测试，`--expect fail` 会因"没有测试跑过"而失败。
  项目的 `accept-red` 命令按范围选择绑定（只对已有绑定的域执行），或对全新域 skip；边界规则不变。
- `packaging/intent-lang-pin.toml` 在 intent-lang v0.4.0 发版后再改到 v0.4.0。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-1 platform-refactor run 01M967367GM3RH2RWFBWM092PJ adr-close stage（delegate-dangerous 下非危险阶段代批）
