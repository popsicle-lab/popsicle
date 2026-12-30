# PDR-015 · 门禁结果按提交复用

> **Status**: Accepted
> **Date**: 2026-12-30
> **Product**: cli-ux
> **Source-Issue**: PROJ-10（feature-spec run 01MB3MRVK0A02WNFT68QY60K0C）
> **Related**: PDR-013（本机门禁可信）· PDR-014（阶段完成只认引擎能检查的判据）· ADR-043（红灯检查）

## Context

`stage complete` 每次都重新执行门禁，不认别的 run 在同一提交上已经通过的结果。来源是研发效能 bot 的建议稿
（`draft-2026-12-30-popsicle-evidence-reuse.md`，用户 2026-12-30 安排开发），以 astra-faber 为样本：

- PR 已合并的 issue 停在验收关不掉：代码与已验过的提交相同，仍要重跑，缓存不在或磁盘不够时跑不完。
- 用户两次口头指示沿用已有的验收结果，popsicle 不认。

起草时回放了 astra-faber 的 342 份门禁记录（只取通过且工作区干净的）：

| 检查 | 有重复的提交 | 多跑的次数 | 不声明范围时能沿用 |
|---|---|---|---|
| accept | 8 | 18（约 3.1 小时，除每个提交最长的一次） | 8 |
| unit | 3 | 10 | 6 |
| spec | 49 | 57 | 57 |
| contract | 1 | 2 | 2 |

缓存在时重复一次只要几秒，所以主要收益是不被缓存、磁盘卡住，不是省时间。
另外，250 份验收证据里有 44 份是另一台机器产生的，记录里是那台机器的绝对路径；文件都已同步到本机，摘要全部对得上。

## Decision

1. **按检查开启，默认不开**：`checks.<name>.reuse: same-commit`。依赖外部环境的检查同一提交也可能结果不同，由项目决定。
2. **沿用的条件**（全部满足才沿用，否则照常执行）：
   1. 当前工作区干净，来源记录也干净，两者 `commit` 相同。未跟踪文件算不干净。
   2. 来源记录是 `passed`，并且真正执行过，不是沿用来的。
   3. 检查指纹相同。指纹由检查名、插值前的 `run` / `evidence` / `assert` / `scope`、`{product}` 的值算出；`{stage}` 只在配置用到时计入，
      `{base_sha}` 只在配置用到且没有声明 `scope` 时计入。`{run_id}` 与 `{evidence_dir}` 每个 run 都不同，不计入。
   4. 声明了 `evidence` 时，来源记录的证据文件还在，摘要对得上。
   5. 同一提交、同一指纹上，来源记录之后没有执行失败的记录：以最近一次真正执行的结果为准。
3. **干净要覆盖整个执行过程**：执行前后都查 `HEAD` 与工作区，执行期间提交变了或文件被改，记录的 `dirty` 记为真，不能当来源。
4. **范围**：`checks.<name>.scope: <命令>` 打印这次要验的单位，每行一个，popsicle 记进记录，不解释含义。声明后按单位判断：
   当前每个单位都能在条件 2 的记录里找到就沿用，可以由几条记录拼出来。命令失败或没有输出时照常执行，并在记录里写明。
5. **沿用也留记录**：状态 `passed`，`reused_from` 列出每个来源的 run、阶段、起止时间与证据，自己不带命令与退出码；`stage complete` 的输出与
   `pipeline status` 写明沿用了哪个 run 在哪个提交上的结果。遥测把执行与沿用分开记，并记沿用省下的原耗时。
6. **强制重跑**：`pipeline stage complete … --no-reuse`，HTTP API 同名字段 `no_reuse`。
7. **红灯检查不沿用**：`accept-red` 即使写了 `reuse` 也每次执行。
8. **来源范围是整个 workspace**：查全部 `runs/*.evidence.json`，包括团队模式下同步来的（PDR-013 Decision 2：客户端执行的门禁结果直接作为证据）。
   证据按状态目录内的相对位置查找，不用记录里的绝对路径。

与建议稿的差别：条件 2.3 的 `{stage}` / `{base_sha}` 只在用到时比较、条件 2.5、Decision 3 与 Decision 8 的路径规则是起草时补的。
建议稿要求 `{product}` 相同，又期望每个提交只执行一次；回放里有的提交由不同产品各验一次，两者不能同时满足，这里取前者。

### 不做

- 按单位给结论的证据格式（别的单位失败不挡本 issue）。
- 导入构建机的结果：PDR-013 Decision 2 定了 CI 证据不做，要先写新决策。
- 给旧记录补指纹：没有指纹的记录不能当来源，每个检查配置在当前提交上先执行一次。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ReuseCheckResultOnSameCommit` | T-CU-0027 |

## Consequences

- 新增 `products/cli-ux/tasks/daily-ops/T-CU-0027-reuse-check-results.md`；`tasks/README.md`、`PRODUCT.md` 更新。
- `products/cli-ux/intents/acceptance.intent` 新增 `ReuseCheckResultOnSameCommit` 与 example；`contracts.intent` 的 goal `realized_by` 增加它。
- 交付另开 feature-delivery：`crates/cli-ux`（`gate.rs`、`project_config.rs`、`workspace.rs`、CLI 与 HTTP API 参数、遥测）、`crates/api-spec/openapi.yaml`、
  `ui/`（run 页标出沿用）、`intent-coder/guides/commands.md`、`tests/golden/`。
- 团队服务端不用改：记录与证据文件已经在同步范围内，存储操作与表结构不变。

## Approval

- **Status**: Accepted（prd 阶段按 delegate-dangerous 代批）
- **Approval date**: 2026-12-30
- **Note**: 用户安排按建议稿开发；上面列出的几处差别由 agent 决定，交付时逐条告知用户。
