---
task_id: T-CU-0058
slug: see-how-far-the-work-is
title: "我一眼看出各项工作走到哪一步"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-031
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目里有 issue"
limits:
  - "看板只能看，不能拖动：状态由引擎推进"
related_intents:
  - "cli-ux/topic#PlaceIssue"
related_next_tasks:
  - T-CU-0041
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-031-machines-specs-and-project-pages.md"
---

# 我一眼看出各项工作走到哪一步

## 本 task 可解答

- "现在有几件事在做，各到哪个阶段？"
- "哪些要我处理，哪些在等别的 issue？"
- "构建机和主干现在好不好？"

## 完成路径

1. 打开首页，先看要我处理的与进行中的，再看机器负载与主干健康。
2. 打开 Issues 的看板，按列看每个 issue 在等什么。
3. 在列表里按议题或产品分组；打开 Runs 看每个 run 走到第几个阶段。

## 可观察的成功标志

- 每个 issue 恰好出现在一列里；首页“待我处理”里有的，看板上也在“要人处理”。
- 等别的 issue 的写明等谁。
- 没有 issue 的列收窄，有内容的列不用横向滚动去找。
- 进行中的写明阶段与谁在做。

## Related Next Tasks

- **T-CU-0041 - 问现在该做哪个**

Decision-Ref: PDR-031、PDR-034
