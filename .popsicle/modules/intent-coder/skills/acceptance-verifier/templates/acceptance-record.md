---
artifact: acceptance-record
---

# 验收记录

## 结论

{一句话：哪些 intent 的哪些子句由机器验收覆盖，人工项几条}

## 改了什么

```yaml
touched:
  bindings: [{绑定文件路径}]
  wiring: [{装配代码路径}]
  intents: [{产品/域#Intent}]
evidence:
  check: accept            # 引擎记录里的检查名
  report: {验收报告路径}
open_items:
  - {子句 ID}: {人工项理由与负责人；没有写 none}
```

## 依据

{testspec 的场景、被测代码的入口；只引用，不粘贴}

## 未覆盖与风险

{没有机器验收的子句及原因}

## 交接

{给文档同步或审查阶段的事项}

## 绑定

- [ ] `intent accept check --strict` 通过
- [ ] 每个改动涉及的 intent 有 ops 或 manual 条目

## 检查清单

- [ ] 没有改任何 .intent 文件
- [ ] 失败项都通过修实现解决，没有改绑定或需求来消音
- [ ] 人工项都写了理由与负责人
