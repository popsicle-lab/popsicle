# PDR-020 · 后台检查任务与本机队列

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-21（feature-spec run 01MB4649TZSG1HQ7Q4Y5YVE3ZQ）
> **Related**: PDR-019（名额）· PDR-015 / PDR-017（证据复用）· ADR-034（工作目录）

## Context

检查在 `stage complete` 里直接执行：发起它的会话断了就停，两个会话会同时各跑一个重任务，跑的时候改了工作目录结果就作废。
用户的抽样里 160 次本机检查有 59 次在排队，累计至少 23.3 小时；另一次统计里 14 次失败有 10 次是中断。

## Decision

### 三种记录

1. **任务**是必须完成的检查：固定项目、run、阶段、检查、提交、起点提交、检查配置、产品。**尝试**是任务的一次执行：机器、执行器、进程、起止时间、
   结局、日志。**证据**仍是门禁记录，由尝试产生，阶段完成时写进 run。一个任务可以有多次尝试，只有最后一次的结果算数。
2. 三者存在机器登记库（`$POPSICLE_HOME/machines.db`，格式 3）。队列跨项目，一个 `$POPSICLE_HOME` 只有一个调度方。

### 提交

3. 检查写 `background: true` 才进队列；不写的照旧在 `stage complete` 里直接执行。
4. 进队列的检查只认提交：工作区不干净时拒绝，提示先提交。同一 run、阶段、检查、提交、配置再次提交得到同一个任务。
5. 同一 run、阶段、检查有新提交时，还没开始的旧任务取消；已经在跑的继续，结果只能证明它自己的提交。
6. `stage complete` 遇到后台检查：有可沿用的证据就沿用；任务已结束就用它的结果；否则提交任务并返回「等待中」，不算门禁失败。`--wait` 一直等到结束。

### 调度

7. 先来先跑。排在前面的任务暂时拿不到名额时，后面不冲突的可以先跑；前面的等满 10 分钟后，不再让后面的在同一台机器上插队。
8. 轮到时先查可沿用的证据。相同的检查（同提交、同指纹且允许沿用）正在跑时等它的结果，不同时跑两份。
9. 等待原因随时可查，区分没有兼容的机器和兼容的机器正忙。
10. 调度进程在有任务时自动启动，用文件锁保证只有一个，没有任务时退出。它不是任务的父进程：每次尝试由独立的执行进程负责。

### 执行

11. 每次尝试在专用检出里执行：popsicle 管理的 git worktree，切到任务的提交并清掉未跟踪文件，保留被 git 忽略的构建缓存。检出按项目重复使用，同时只给一次尝试用。
12. 开始前检查：`resources.disk_gb` 要求的可用磁盘、`preflight` 命令。不满足记为环境失败。
13. 结局分为：通过、代码失败、环境失败、中断、取消、超时、未知。退出码 75（`EX_TEMPFAIL`）与 preflight 失败是环境失败；被信号终止是中断；
    `timeout_minutes` 到时终止并记超时。环境失败与中断自动重试，次数由 `retries` 定，默认 1；代码失败不重试。
14. 记录排队时间与执行时间，分开统计。

### 恢复

15. 调度进程启动时先对账：执行进程还在（进程号与启动时间都相同）就继续占用；进程不在了且没有结果，先终止它留下的子进程，再记中断、归还名额。
    不按心跳超时释放。
16. 结果只写一次：尝试已有结局时，迟到的回报被忽略；旧尝试的回报不改变新尝试。
17. 取消：没开始的直接取消；在跑的终止进程组后记取消。

### 边界

18. 不触发、不接管 GitHub 工作流。`stage complete` 直接执行的检查不占名额；项目原有的互斥保护保留。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `SubmitCheck`、`ProveWithJobResult` | T-CU-0033 |
| 2 | `StartAttempt`、`FinishAttempt`、`ReconcileAttempt`、`CancelJob` | T-CU-0033 / T-CU-0034 |

## Consequences

- 新增 `products/cli-ux/intents/queue.intent`、`tasks/daily-ops/T-CU-0033-run-checks-in-background.md`、`tasks/troubleshooting/T-CU-0034-why-is-my-check-waiting.md`。
- 交付：`crates/storage/src/queue.rs`、`crates/cli-ux/src/queue.rs`、`gate.rs`、`workspace.rs`、命令与 API、`intent-coder/guides/commands.md`。
- 团队存储协议不变：任务只在执行它的机器上，证据照旧同步。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P3；默认不进队列、10 分钟、重试 1 次、退出码 75 由 agent 决定）
