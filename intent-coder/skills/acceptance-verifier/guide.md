# acceptance-verifier 指南（popsicle 约定）

方法见 `vendor/intent-lang/implement-testspec/SKILL.md`，这里只写 popsicle 的约定。

随包分发的那份是 intent-lang 0.6.0 的原文，4b 一节还教人用 `panic("not implemented")` / `todo!()` 占位。**占位以本指引为准**：
什么也不做、正常返回（Python `pass`、Go `return nil`、Rust `Ok(())`）。抛异常的占位只说明测试没跑成，`red` 过不去。

## 边界

- 交付类流水线声明了 `boundary: delivery`：本 run 改了任何 `products/**/*.intent`，阶段完成会被引擎拒绝。
  需求写错了：停下，开 `feature-spec` issue 改需求，再回来。
- 通过与否由引擎执行的命名检查 `accept` 决定（项目在 `.popsicle/project.yaml` 的 `checks.accept` 绑定命令，
  通常带 `evidence` 与 `assert: {field: gate.verdict, op: "!=", value: fail}`）。阶段文档不写“已通过”，只引用检查记录。

## 两次用到本指引

| 阶段 | 做什么 | 引擎判定 |
|---|---|---|
| `red`（交付流水线的第一步，不要求文档） | 目标 intent 写好 `ops` 或 `manual`，补上能编译的空实现：什么也不做、正常返回，不抛异常（`todo!()`、`raise` 只说明测试没跑成）；不改行为 | `accept-red`：目标 intent 都在报告里，且至少一条目标子句观察到行为违反（`failure.origin` 是 `violation`）；编译失败、环境错误、准备或绑定出错、未触发都不算。intent-lang 0.6.0 及更早的报告不写来源，不能当红灯 |
| `verify` | 实现完成后补齐绑定，处理失败与人工项，写验收记录 | `accept`：当初红的子句都已通过；并与祖先提交上的结果逐条对比覆盖 |

覆盖变差（检查记录的 `coverage.lost`）要么恢复绑定，要么在记录里写明为什么不再验证；不要用删绑定来消掉失败。

生成的场景由求解器挑，可能只挑到极端状态。关键规则另写几个贴近真实的用例，用 `--coverage` 并进同一份报告；
再故意改错实现，确认验收会失败在那条子句上。

## 文件放在哪

| 产物 | 位置 |
|---|---|
| 绑定文件 | 与被测服务同仓，按项目约定（例如 `services/<服务>/accept/<域>.intent.bind.toml`）；一个域文件一份 |
| 装配代码（夹具、读状态、调操作的函数） | 被测服务的测试目录，绑定里只调用它 |
| 验收报告 | `accept` 检查的 `evidence`，引擎记录摘要 |

## 子句引用

一律写 `<产品>/<域>#<Intent>/<子句标签>`，例如 `catalog/product#UpdateProduct/editor`；frame 是 `…#UpdateProduct/frame`。

## 迁移期间

没有绑定的 intent 在报告里是人工待定项。项目在改写完成前用宽松门禁（只拦失败项），改写完成的产品切严格门禁；
这由项目的 `checks.accept` 命令决定，本技能不改门禁。
