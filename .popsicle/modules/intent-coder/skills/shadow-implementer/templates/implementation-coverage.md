---
artifact: implementation-coverage
---

# 实现记录

## 结论

{一句话：实现了哪些 intent / 决策条款}

## 改了什么

```yaml
touched:
  intents: [{产品/域#Intent}]
  decisions: [{产品/ADR-0004#D7，没有写 none}]
  packages: [{代码包或 crate 路径}]
evidence:
  check: unit
open_items:
  - {事项}: {负责人；没有写 none}
```

## 依据

{对应的 intent 子句、ADR 条款与文件清单；只引用}

## 未覆盖与风险

{没有实现的子句、与决策的偏离及原因}

## 交接

{给验收阶段：哪些 intent 需要新增或更新绑定}

## Scope Checklist

- [ ] 涉及的 intent 与决策条款已列出
- [ ] 文件清单已核对

## 检查清单

- [ ] 没有改任何 .intent 文件
- [ ] 单元测试在本机通过（引擎在阶段完成时再跑 unit 检查）
