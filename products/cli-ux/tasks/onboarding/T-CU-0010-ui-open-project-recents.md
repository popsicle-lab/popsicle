---
task_id: T-CU-0010
slug: ui-open-project-recents
title: "我用桌面 UI 打开项目并在欢迎页看到最近项目"
journey_stage: onboarding
audience: ["end-user", "maintainer"]
task_type: 操作指南
decision_ref: PDR-003
last_updated: 2026-06-11
last_verified: ~
intent_kind: produce
involved_features: ["ui", "ProjectPicker", "ProjectSwitcher", "global.json"]
prerequisites:
  - "已安装 popsicle CLI（网页 UI 内嵌于二进制）"
limits:
  - "不含 Apple 签名 / Gatekeeper 绕过（ADR-016 D-603）"
related_intents:
  - "acceptance.intent#UiProjectOpenPersistsRecents"
related_next_tasks:
  - T-CU-0009
  - T-CU-0002
fact_cite:
  - "products/cli-ux/decisions/adr/ADR-016-ui-project-switcher.md"
  - "docs/baseline/2026-06-11/cli-ux-project-ui/"
---

# 我用桌面 UI 打开项目并在欢迎页看到最近项目

## 本 task 可解答

- "怎么打开网页界面？"
- "网页上怎么选项目、看最近打开过的仓库？"
- "UI 里换项目后，CLI 的 global.json 会不会一起更新？"

## 前提与限制

网页 UI 由 `popsicle serve` 提供（ADR-038、ADR-040），只在本机 `127.0.0.1` 可用；浏览器经带令牌的地址进入。

## 完成路径

1. 在项目目录执行 `popsicle ui`：复用或启动本地 daemon，并用带令牌的地址打开浏览器，当前项目即该目录。
2. 在欢迎页 `ProjectPicker` 输入项目目录的绝对路径，或点最近项目卡片；未初始化的目录会先确认再 `init`。
3. 进入主界面后，侧栏 `ProjectSwitcher` 显示当前项目并可切换已注册项。
4. 关闭浏览器标签后再次 `popsicle ui`，最近列表仍包含刚打开的项目（`last_opened_at` 已写入 `global.json`）。
5. 可选：在终端 `popsicle doctor --format json` 确认 `workspace_root` 与 UI 一致。

## 可观察的成功标志

- `popsicle ui` 输出 `url` 并打开浏览器（`browser_opened: true`）。
- `~/.popsicle/global.json` 中对应 `ProjectEntry.last_opened_at` 更新。
- 侧栏与欢迎页列出已注册项目（最多 12 条 MRU）。

## Related Next Tasks

- T-CU-0009
- T-CU-0002

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] 完成路径无 if-else 分支
- [x] Related Next Tasks ≥ 1
