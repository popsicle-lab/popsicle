# acceptance-verifier 指南（popsicle 约定）

方法见 `vendor/intent-lang/implement-testspec/SKILL.md`，这里只写 popsicle 的约定。

## 边界

- 交付类流水线声明了 `boundary: delivery`：本 run 改了任何 `products/**/*.intent`，阶段完成会被引擎拒绝。
  需求写错了：停下，开 `feature-spec` issue 改需求，再回来。
- 通过与否由引擎执行的命名检查 `accept` 决定（项目在 `.popsicle/project.yaml` 的 `checks.accept` 绑定命令，
  通常带 `evidence` 与 `assert: {field: gate.verdict, op: "!=", value: fail}`）。阶段文档不写“已通过”，只引用检查记录。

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
