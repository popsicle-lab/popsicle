# shadow-implementer 指南

交付类流水线（`feature-delivery`、`fix-regression`、`platform-refactor`）的实现阶段：把已经定好的规约
（intent 子句 + ADR / RFC 的文件清单）落成代码与测试。名字沿用历史，与“影子并行”无关；只有迁移流水线
才有影子并行，见文末。

```
feature-spec / feature-arch-spec（规约完成）
    → shadow-implementer（本技能，门禁 unit）
    → acceptance-verifier（门禁 accept）
    → living-doc-author
```

## 开始前

1. **规约已就绪**：关联 task 的 `related_intents` 都能解析（`feature-delivery` 的 `issue start` 已由引擎检查），
   `popsicle tool run intent-validate path=products/<产品>` 通过。没有对应的 intent → 这不是交付工作，先走规约类流水线。
2. **文件清单**：ADR / RFC 写明了要新建或修改的路径。
3. **检查已绑定**：`popsicle doctor --format json` 的 `checks_unbound` 为空；`pipeline next` 列出本阶段的 `unit` 命令。

## 做什么、不做什么

| 做 | 不做 |
|---|---|
| 按清单改代码与测试 | 发明清单之外的接口 |
| 每条子句有测试，测试写出子句 ID | 改 `.intent`（交付边界，引擎会拒绝本阶段完成） |
| 实现记录写清偏离决策之处 | 在记录里抄测试输出、写“已通过”（以引擎的 unit 检查记录为准） |
| 列出需要新增或更新验收绑定的 intent | 写验收绑定（那是下一阶段 acceptance-verifier 的事） |

## 引用写法

intent：`<产品>/<域>#<Intent>/<子句标签>`，例如 `catalog/product#UpdateProduct/editor`；决策条款：`<产品>/ADR-0004#D7`。

## Issue 与 task

实现记录提交前核对 `popsicle issue show <key> --format json` 的 task 关联：实现覆盖的既有 task 已 linked；
暴露出的新用户旅程登记为 proposed，交给后续的规约 issue。

## 迁移流水线里的用法

`migration-slice-delivery`、`migration-preserve` 也用本技能。那里旧系统仍是主路径：新代码与旧系统并行，
由下一阶段 `equivalence-baseline` 用 golden 对账；有意改变旧行为的地方写进实现记录的“未覆盖与风险”，
交给 equivalence 登记 divergence。逐行平移（verbatim）没有影子并行，记录里如实写明。
