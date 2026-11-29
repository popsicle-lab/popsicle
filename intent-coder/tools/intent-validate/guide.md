# intent-validate 使用指南

按产品调用 intent-lang 的整目录检查，把结果汇总成一份报告。popsicle 自己不解析 `.intent`：
导入、跨文件的 goal 认领、重复声明、结构检查、Z3 验证全部由 `intent check <目录>` 判定。

## 用法

```bash
popsicle tool run intent-validate path=products                 # 全部产品
popsicle tool run intent-validate path=products/catalog format=text
popsicle tool run intent-validate path=products include_asis=true
```

| 参数 | 默认 | 说明 |
|---|---|---|
| `path` | `products` | `products` 逐个产品检查 `products/<产品>/intents/`；也可给单个产品、文件或目录 |
| `format` | `json` | `json` 输出 `popsicle.intent_validate`；`text` 每个产品一行，附前 10 条错误 |
| `include_asis` | 空 | `true` 时 `@asis` 意图也参与验证 |

严格程度按产品配置（`.popsicle/project.yaml`）：

```yaml
intent:
  version: "0.3.1"          # intent CLI 的最低版本（可写到修订号）；doctor 与本工具都检查
  strict_products: [catalog] # 这些产品加 --strict：未认领、缺 example 等结构问题为错误
```

## 退出码

| exit | 含义 |
|---|---|
| `0` | 每个目标的 `intent.check_report` 都是 `ok: true` |
| `1` | 任一目标不通过（类型或导入错误、验证失败、`--strict` 下的结构问题、程序级错误） |
| 报错 | 找不到 `intent` 或版本低于要求：按提示安装 / 升级 intent-lang |

## JSON

```json
{
  "kind": "popsicle.intent_validate",
  "intent_version": "0.3.0 (4f5b838)",
  "targets": [
    {
      "product": "catalog",
      "path": "products/catalog/intents",
      "strict": true,
      "ok": false,
      "summary": { "files": 9, "verified": 40, "failed": 1, "errors": 2, "warnings": 0 },
      "program": { "unclaimed_intents": [], "goals_without_realizer": [] },
      "errors": [{ "level": "error", "code": "S0001", "file": "…", "line": 3, "message": "…" }],
      "failed": [{ "file": "…", "name": "UpdateProduct", "status": "failed", "detail": "…" }]
    }
  ],
  "ok": false
}
```

完整的诊断与反例看 `intent --format json check <目录>`（字段见 intent-lang 的 `docs/protocol/artifacts.md`）。

## 不要

- 不要把多个文件拼成一个再检查：文件是作用域，目录是程序，这由 intent-lang 处理。
- 不要按文件名推断规约（没有特殊文件名）；一个产品的意图就是 `intents/` 下的全部 `.intent` 文件。
