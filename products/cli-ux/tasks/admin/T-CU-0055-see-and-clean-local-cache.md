---
task_id: T-CU-0055
slug: see-and-clean-local-cache
title: "我看 popsicle 在本机存了什么，清掉不用的"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-029
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "本机用过 popsicle"
limits:
  - "只清能重新生成的；状态库、阶段文档与门禁证据从不删除"
  - "已收尾的 worktree 只列出，由你自己删"
related_intents:
  - "cli-ux/team#CleanStored"
related_next_tasks:
  - T-CU-0035
  - T-CU-0050
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-029-team-copy-merge-and-cache.md"
---

# 我看 popsicle 在本机存了什么，清掉不用的

## 本 task 可解答

- "`~/.popsicle` 里哪些能删？"
- "磁盘是不是被 worktree 占满的？"
- "清理会不会把证据删掉？"

## 完成路径

1. `popsicle cache`：每一项的大小，能不能清，不能清的原因。
2. `popsicle cache clean --dry-run`：先看会删什么。
3. `popsicle cache clean`：删除能重新生成且没有人在用的。
4. 已收尾的 worktree 按列出的命令自己删；`git worktree remove` 遇到没提交的改动会拒绝。

## 可观察的成功标志

- 清理前后 `issue list`、`pipeline status`、`doc show` 的内容不变。
- 正在使用的技能包、后台检查的检出不在清理之列，并写明谁在用。

## Related Next Tasks

- **T-CU-0035 - 统一安装、选择和升级技能包**
- **T-CU-0050 - 确认交付真的结束了**

Decision-Ref: PDR-029
