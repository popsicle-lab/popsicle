---
name: implement-testspec
description: 从 .intent 的 testspec 出发落地可执行验收：起草 .intent.bind.toml binding（M-A2 LLM 起草、人工确认），跑 intent accept gen/run，处理 acceptance_report 中的 failed/blocked/manual-pending 项。当用户要"实现测试"、"落地 testspec"、"写 binding"、"跑验收"或验证实现是否满足 .intent 需求时使用。本技能只做验收侧，不修改 .intent 需求文件——需求由 write-intent 技能在独立会话中产出（反勾结原则，见 docs/lang/LLM.md）。
---

# testspec → 可执行验收（binding 起草 + accept 管线）

读 `intent testspec` 的场景草稿，起草 binding，把验收跑起来，按子句 ID
归因结果。执行链路（gen/run）是确定性的；本技能的智能只用在**起草 binding**
和**解读报告**上。

## 边界（反勾结原则）

本技能**只做验收，不改需求**：

- 禁止修改 `.intent` 文件。若发现需求本身可疑（例如公式与业务常识相悖），
  停下来向用户报告，由需求侧（write-intent 技能、独立会话）修正；
- 禁止手改生成的 `test_acceptance.py`（确定性产物，重新 gen 会覆盖）；
- 允许创建/修改：`.intent.bind.toml`、被测代码的测试辅助（fixture）、
  manual 项的手写测试。

## 工作流

```
Task Progress:
- [ ] 1. 读 testspec，弄清要验收哪些场景
- [ ] 2. 读被测代码，起草 binding（人工确认后固化）
- [ ] 2b. intent accept check --strict —— 绑定与需求逐条对得上
- [ ] 3. intent accept gen —— 检查生成的 pytest 合理
- [ ] 4. intent accept run —— 解读 acceptance_report
- [ ] 5. 处理 manual-pending 项（手写测试或向用户要签署）
```

**1. 读 testspec**

```bash
intent --format json testspec <file>.intent
```

每行场景带 `clause_ids`（如 `TransferSafe/debit`）和 `executability`
（`machine` | `manual`）。manual 行（量词子句、不可观测状态）机器管线
覆盖不了，记下来留给第 5 步。

**2. 起草 binding（M-A2 的核心：LLM 起草、人工确认）**

先读被测代码，找到 intent 中每个 type / 状态 / 操作对应的构造器、属性、
函数与异常类型，然后写 `<file>.intent.bind.toml`：

```toml
[meta]
intent_file = "transfer.intent"
adapter = "python-pytest"        # 当前唯一适配器
target = "bank_demo"             # 被测 Python 模块

[types.Account]                  # intent 的 type 怎么构造
construct = "bank_demo.Account(owner={owner}, balance={balance}, active={active})"

[state."Account.balance"]        # 抽象状态怎么读；未声明 = 不可观测 → 人工项
read = "{self}.balance"

[ops.TransferSafe]               # intent 怎么调用
call = "bank_demo.transfer({sender}, {receiver}, {amount})"
reject_signal = "raises"         # else reject 在实现里长什么样：raises | returns_error:<pattern>
error_type = "bank_demo.TransferError"
```

约束：声明式、无控制流——binding 是数据不是程序。ensure 引用的每个状态路径
都要有 `state.*` 条目，否则该子句降级为人工项。
故意不做机器验收的 intent 显式登记，写明原因：

```toml
[manual.ExportLedger]
reason = "依赖外部对账系统，没有可调用的接口"
```

**草稿必须给用户过目确认后再进入下一步**（binding 是进 git 的受审查工件）。

**2b. 静态核对**

```bash
intent --format json accept check <file>.intent --strict
```

不生成、不执行，秒级完成。逐条处理 `findings`：

| code | 含义 | 动作 |
|------|------|------|
| `B0001`/`B0002`/`B0004` | 条目指向需求里不存在的 intent / 类型 / 字段（多半是需求改了名） | 按需求里的新名字改条目，或删掉 |
| `B0003` | 模板占位符不是字段 / 参数 | 改模板 |
| `B0005` | intent 既没有 `ops` 也没有 `manual` | 补 `ops`；确实做不了机器验收的写 `manual` 并给原因 |
| `B0006` | `manual` 条目无效或与 `ops` 重复 | 二选一 |

`ok` 为 `true` 再进入下一步。需求文件改动之后，先跑这一步再跑验收。

**3. 生成并抽查**

```bash
intent accept gen <file>.intent          # 默认输出到 intent-accept/
```

抽查 `intent-accept/test_acceptance.py`：断言消息应内嵌 `clause <ID>`；
example 块应成为 happy-path 用例。生成失败（退出码 2）时先看第 2b 步的
发现：`accept gen` 生成前也会跑同样的核对。

**4. 执行与解读**

```bash
intent accept run <file>.intent --gate strict
```

读 `intent-accept/acceptance_report.json`（schema 见
`docs/protocol/artifacts.md` 的 `intent.acceptance_report`），按子句状态归因：

| status | 含义 | 动作 |
|--------|------|------|
| `failed` | 实现违反该子句（`detail` 有断言消息与场景） | 是**实现的 bug**，修实现，不许改需求或 binding 来"消音" |
| `blocked` | 同测试内更早断言失败，从未被求值 | 先修上游 failed，重跑 |
| `manual-pending` | 不可机检 | 进第 5 步 |

binding 写错（如 `read` 表达式拼错属性名）也会表现为 failed，先核对
`detail` 里的实际值再下结论。

**5. 人工项**

对每个 manual-pending 子句：能补 `state.*` 观测的补 binding 后重跑；
真不可机检的（量词子句）写独立的手写测试并向用户说明，由用户签署确认。

## 验收标准

`intent accept run --gate strict` 退出码 0（全部子句 passed、无 pending），
或所有剩余 pending 项已向用户交代清楚并获得确认。
