---
task_id: T-CU-0032
slug: declare-build-resources
title: "我说明这台机器能跑什么、同时跑多少"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-019
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "本机已登记（T-CU-0028）"
limits:
  - "名额只约束经 popsicle 分配的任务"
related_intents:
  - "cli-ux/machine#ReserveMachine"
  - "cli-ux/machine#ReleaseReservation"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-019-build-resources.md"
---

# 我说明这台机器能跑什么、同时跑多少

## 本 task 可解答

- "这台机器能不能跑这个检查，为什么不能？"
- "两个项目会不会同时在上面各跑一个重任务？"
- "GitHub 的 runner 也在这台机器上，怎么登记？"
- "资源池会不会把名额算两遍？"

## 完成路径

1. `popsicle machine configure --slots 4 --role build,dev --tool docker,rust` 声明名额、角色与工具。
2. 在 `.popsicle/project.yaml` 给检查写 `resources`，例如 `{slots: 3, tools: [docker], exclusive: [cargo-target]}`。
3. 需要分组时 `popsicle machine pool add <池> [--machine <机器>]`，检查里写 `pool: <池>`。
4. GitHub 管理的 runner 用 `popsicle machine executor add <名字> --kind github-actions` 登记；popsicle 不向它派单。
5. `popsicle machine fit <检查>` 查看每台机器能否承接与原因。

## 可观察的成功标志

- 一台机器放进两个池、关联两个项目、只剩一个重任务的名额时，第二个申请得到 `slots_full`。
- 缺工具、平台不符、名额已满、互斥冲突、机器暂停的原因各不相同。
- 没有配置时名额为 1。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-019
