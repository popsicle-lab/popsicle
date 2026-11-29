---
artifact: intent-spec-record
---

# 规约记录

## 结论

{一句话：本 run 新增 / 改写了哪些业务操作的规则}

## 改了什么

```yaml
touched:
  files: [{products/产品/intents/域.intent}]
  intents: [{产品/域#Intent}]
  concepts: [{concept:命名空间.名字，没有写 none}]
evidence:
  check: spec
open_items:
  - {验收行或子句}: {待需求方确认的事项与负责人；没有写 none}
```

## 依据

| task 验收行 | 子句 ID | 例子 |
|---|---|---|
| {T-XXXX#1} | {产品/域#Intent/标签} | {example 标题，没有写“待真实值”} |

## 未覆盖与风险

{没有写成子句的验收行及原因；原文里并列翻译、未裁决的冲突}

## 交接

| 旧名 | 新位置 |
|---|---|
| {旧 intent 名，没有改名写 none} | {产品/域#Intent/子句 或 frame} |

## 起草

- [ ] 业务域已列出，每个域一个文件
- [ ] 领域类型来自概念模块或 concepts/，域文件只留局部类型
- [ ] 每个业务操作一条 intent，goal 的 realized_by 完整

## 检查清单

- [ ] `intent check <产品 intents 目录>` 通过（严格产品加 --strict）
- [ ] 例子用的是真实业务值
- [ ] 原文里的冲突如实并列，没有私自挑一方
- [ ] 没有改任何 *.intent.bind.toml
