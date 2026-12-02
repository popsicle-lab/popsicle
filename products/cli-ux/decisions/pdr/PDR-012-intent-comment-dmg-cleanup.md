# PDR-012: 清理 acceptance.intent 注释中的 DMG 残留

- **Status**: Accepted
- **Date**: 2026-12-13
- **Issue**: PROJ-123
- **Supersedes**: —
- **Superseded-by**: —

## Context

PDR-011 去掉 macOS DMG 打包后，`products/cli-ux/intents/acceptance.intent` 第 204 行
`query_anchors` 注释仍写「DMG 装完 popsicle，新项目还要单独 clone intent-coder 吗？」。
PROJ-122（feature-delivery）曾尝试顺手清理，被 verify 阶段的边界机验拦截：
交付 run 不得修改 `.intent` 需求文件，即使只是注释。用户明确要求「把 DMG/Tauri
相关的内容都去掉」，故开此 spec issue 合规完成。

## Decision

注释改为「装完 popsicle，新项目还要单独 clone intent-coder 吗？」。
纯注释修改，不改变任何 acceptance 子句的语义；`ReleaseInstallExposesCli`
及其它 intent block 均不受影响。

## Consequences

- `products/cli-ux/intents/acceptance.intent` 第 204 行删除「DMG 」二字。
- 全仓活文档（排除不可变历史决策记录 ADR-015/016、proposals、文章）中
  DMG / Tauri 引用归零。
- 无 task、无 PRODUCT.md 变更——T-CU-0012 已在 PROJ-121 重写。
