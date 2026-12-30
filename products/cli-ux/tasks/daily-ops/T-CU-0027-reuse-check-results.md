---
task_id: T-CU-0027
slug: reuse-check-results
title: "同一提交已经验过，我完成阶段时直接沿用那次的门禁结果"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-017
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: validate
involved_features: ["pipeline", "stage", "checks", "evidence"]
prerequisites:
  - "项目在 .popsicle/project.yaml 的这个检查上写了 reuse: same-commit"
  - "同一提交上已有别的 run（或本 run 更早的阶段）真正执行并通过这个检查"
limits:
  - "工作区有未提交或未跟踪的文件时照常执行"
  - "红灯检查 accept-red 每次都执行"
  - "只认 popsicle 引擎执行的结果，不认构建机的结果"
related_intents:
  - "cli-ux/acceptance#ReuseCheckResultOnSameCommit"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-015-reuse-check-results-by-commit.md"
  - "products/cli-ux/decisions/pdr/PDR-017-reuse-needs-equal-environment.md"
---

# 同一提交已经验过，我完成阶段时直接沿用那次的门禁结果

## 本 task 可解答

- "这个提交已经验收过了，为什么还要再跑一遍？"
- "PR 已经合并，issue 停在验收，怎么不重跑就关掉？"
- "这次通过是真跑的，还是沿用了哪个 run 的结果？"
- "怎么强制重跑一次？"
- "另一台机器上通过的结果能不能用？换了工具版本呢？"

## 前提与限制

沿用要同时满足：检查开了 `reuse`；工作区干净；提交、检查配置与产品都和来源记录相同；执行环境等价；来源记录真正执行并通过，之后没有执行失败的记录；
证据文件还在且没被改过。有一条不满足就照常执行。依赖外部环境（例如连 staging）的检查不要开。

执行环境的等价由 `environment` 判断：一条很快的命令，打印结果除提交之外还依赖的东西，输出相同才沿用，在哪台机器执行都一样。没有声明时只沿用同一台机器执行的结果，换工具版本后要用 `--no-reuse`。

## 完成路径

1. 在 `.popsicle/project.yaml` 给检查开启沿用。命令只验改动涉及的部分时，再写 `scope`：一条很快的命令，每行打印一个这次要验的单位。

   ```yaml
   checks:
     unit: {run: "make check", reuse: same-commit, environment: "uname -sm && rustc --version"}
     accept:
       run: "make accept BASE={base_sha} OUT={evidence_dir}"
       evidence: "{evidence_dir}/report.json"
       reuse: same-commit
       scope: "tools/affected-products {base_sha}"
   ```

2. 提交全部改动，确认 `git status` 干净。PR 已合并的 issue，把工作目录快进到主干上包含它、并且已有通过记录的提交。
3. `popsicle pipeline stage complete <stage> --run <run>`。命中时不执行命令，输出写明沿用了哪个 run 在哪个提交上的结果；要重跑就加 `--no-reuse`。

`scope` 声明后按单位判断：当前每个单位都有通过记录才沿用，可以来自几个 run。没有声明 `scope` 而命令用到 `{base_sha}` 时，起点提交也要相同。

## 可观察的成功标志

- 同一提交上第二个 run 完成阶段时检查命令没有执行，`pipeline status` 的 `checks` 里该记录为 `passed`，`reused_from` 指向第一个 run。
- 条件不满足或用了 `--no-reuse` 时命令照常执行，记录里没有 `reused_from`。

形式化定义：[`acceptance.intent#ReuseCheckResultOnSameCommit`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0004 - 查询 pipeline 状态并推进 stage](T-CU-0004-pipeline-stage-advance.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」5 个用户原话问句
- [x] Related Next Tasks ≥ 1

Decision-Ref: PDR-015、PDR-017
