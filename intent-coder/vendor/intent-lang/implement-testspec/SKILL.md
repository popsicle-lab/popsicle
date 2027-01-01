---
name: implement-testspec
description: 从 .intent 的 testspec 出发落地可执行验收：起草 .intent.bind.toml binding（Python / Go / Rust 适配器，LLM 起草、人工确认），跑 intent accept gen/run，处理 acceptance_report 中的 failed/blocked/unexercised/manual-pending 项。当用户要"实现测试"、"落地 testspec"、"写 binding"、"跑验收"或验证实现是否满足 .intent 需求时使用。本技能只做验收侧，不修改 .intent 需求文件——需求由 write-intent 技能在独立会话中产出（反勾结原则，见 docs/lang/LLM.md）。
---

# testspec → 可执行验收（binding 起草 + accept 管线）

读 `intent testspec` 的场景草稿，起草 binding，把验收跑起来，按子句 ID
归因结果。执行链路（gen/run）是确定性的；本技能的智能只用在**起草 binding**
和**解读报告**上。

## 边界（反勾结原则）

本技能**只做验收，不改需求**：

- 禁止修改 `.intent` 文件。若发现需求本身可疑（例如公式与业务常识相悖），
  停下来向用户报告，由需求侧（write-intent 技能、独立会话）修正；
- 禁止手改生成的测试文件（`test_acceptance.py`、`*_acceptance_test.go`、
  `tests/*_acceptance.rs`；确定性产物，重新 gen 会覆盖）；
- 允许创建/修改：`.intent.bind.toml`、被测代码的测试辅助（fixture）、
  manual 项的手写测试。

## 工作流

```
Task Progress:
- [ ] 1. 读 testspec，弄清要验收哪些场景
- [ ] 2. 读被测代码，起草 binding（人工确认后固化）
- [ ] 2b. intent accept check --strict —— 绑定与需求逐条对得上
- [ ] 3. intent accept gen —— 检查生成的 pytest 合理
- [ ] 4. intent accept run —— 解读 acceptance_report（实现还没有时用 4b 的 --expect fail）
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
函数与错误形态，再按被测代码的语言选适配器：

| `adapter` | 生成的测试 | `target` 的含义 | 拒绝信号 `reject_signal` |
|---|---|---|---|
| `python-pytest` | `<out>/<绑定名>/test_acceptance.py` | 要 import 的模块 | `"raises"` + `error_type = "<异常类型>"`；或 `"returns_error:<含 {result} 的表达式>"` |
| `go-test` | `<target>/<绑定文件名>_acceptance_test.go`，与被测代码同包 | 包目录（相对绑定文件） | `"errors_is:<错误值>"`：调用返回 `error`，`errors.Is(err, <错误值>)` 成立 |
| `rust-cargo` | `<target>/tests/<绑定文件名>_acceptance.rs` | crate 目录（含 `Cargo.toml`，相对绑定文件） | `"err:<模式>"`：调用返回 `Err(<模式>)`，模式写到错误枚举的变体 |

然后写 `<file>.intent.bind.toml`：

```toml
[meta]
intent_file = "transfer.intent"
adapter = "python-pytest"
target = "bank_demo"             # 被测 Python 模块
name = "python"                  # 报告里的来源名；同一 intent 的多份绑定必须不同

[types.Account]                  # intent 的 type 怎么构造
construct = "bank_demo.Account(owner={owner}, balance={balance}, active={active})"

[state."Account.balance"]        # 抽象状态怎么读；未声明 = 不可观测 → 人工项
read = "{self}.balance"

[ops.TransferSafe]               # intent 怎么调用
call = "bank_demo.transfer({sender}, {receiver}, {amount})"
reject_signal = "raises"         # else reject 在实现里长什么样（见上表）
error_type = "bank_demo.TransferError"
```

Go 与 Rust 的写法（模板里是目标语言的表达式；intent 的 `Int` 在 Go 里是 `int64`、
在 Rust 里是 `i64`，参数按这个类型传给 `call`）：

```toml
# go-test
[types.Account]
construct = "&Account{Owner: {owner}, Balance: {balance}, Active: {active}}"
[state."Account.balance"]
read = "{self}.Balance"
[ops.TransferSafe]
call = "Transfer({sender}, {receiver}, {amount})"   # 返回 error
reject_signal = "errors_is:ErrRejected"

# rust-cargo
[types.Account]
construct = "bank::Account { owner: {owner}.to_string(), balance: {balance}, active: {active} }"
[state."Account.owner"]
read = "{self}.owner.clone()"                        # 非 Copy 的值要 clone
[ops.TransferSafe]
call = "bank::transfer(&mut {sender}, &mut {receiver}, {amount})"
reject_signal = "err:bank::TransferError::InsufficientFunds | bank::TransferError::InactiveAccount"
```

枚举值在 Go、Rust 里必须写出拼法（Python 可省，省略时是变体名字符串）：

```toml
[enums.Status]
variant = "bank::Status::{variant}"
```

被测对象要先起数据库、起服务时，用夹具；`{world}` 可以出现在 `construct`、`read`、
`call` 与 `teardown` 里。模板只调用被测项目自己的装配函数，逻辑写在装配代码里：

```toml
[fixture]
setup = "accept::World::open().await"   # 每个测试开头调用一次，值就是 {world}
teardown = "{world}.close().await"      # 每个测试结束时调用，断言失败也会调用
async = true                            # Python 用 asyncio.run，Rust 用 #[tokio::test]；go-test 不支持
```

有推演反例（`intent --format json explore` 的输出）时，用同一份绑定放到实现上逐步执行：

```bash
intent replay trace.json --binding <绑定>
```

`reproduced` 是实现也会坏，修实现；`not-reproduced` 时看 `first_divergence`，确认实现是因为
拒绝了坏的那一步才没有坏。消息先后、重发、丢失不用配置；轨迹里有断线、重连时绑定要写
（装配函数让被测实现真的断开）：

```toml
[environment]
disconnect = "accept::cut({channel})"   # {channel} 是通道名字符串
reconnect = "accept::mend({channel})"
```

拒绝信号只写业务上的拒绝：写成 `Exception` 这样的大类，实现崩溃也会被当成拒绝；
漏写一种，那种拒绝会被当成意外的错误（`errored`）。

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
| `B0007` | 写法与适配器不符（别的适配器的 `reject_signal`、`go-test` 下 `async = true`） | 按上表改 |
| `B0008` | `--coverage` 文件里的子句标签指向不存在的子句 | 改手写测试的标签 |

`ok` 为 `true` 再进入下一步。需求文件改动之后，先跑这一步再跑验收。

**3. 生成并抽查**

```bash
intent accept gen <file>.intent          # 清单写到 intent-accept/<绑定名>/
```

抽查生成的测试文件（位置见第 2 步的表）：失败消息应内嵌 `clause <ID>`；
example 块应成为 happy-path 用例。生成失败（退出码 2）时先看第 2b 步的
发现：`accept gen` 生成前也会跑同样的核对。

**4. 执行与解读**

```bash
intent accept run <file>.intent --gate strict
# 同一 intent 的多份绑定（进程内一份、黑盒一份）与手写测试的结果，合成一份报告：
intent accept run <file>.intent --binding a.bind.toml --binding b.bind.toml --coverage e2e.xml
```

读 `intent-accept/acceptance_report.json`：`clauses[]` 每项是一条子句，`status`
是合并后的结论，`sources[]` 是每个来源（每份绑定、每个 `--coverage` 文件）各自的结论。
按 `status` 归因：

| status | 含义 | 动作 |
|--------|------|------|
| `failed` | 观察到实现违反该子句（`failure.origin` 为 `violation`；`detail` 有失败消息，`scenario` 有场景） | 是**实现的 bug**，修实现，不许改需求或 binding 来"消音" |
| `blocked`，`failure` 非空 | 该检查它的测试自己出了错，没有结论 | 看 `failure.stage`，见下 |
| `blocked`，`failure` 为 `null` | 同测试内更早断言失败，从未被求值 | 先修上游 failed，重跑 |
| `unexercised` | 子句是 `A ==> B`，场景都通过但 `A` 从没成立过，等于没检查 | 看 `reason`，见下 |
| `skipped` | 只有被跳过的手写测试声称覆盖它 | 让那个测试真正跑起来 |
| `manual-pending` | 不可机检 | 进第 5 步 |

一条子句在一份绑定里是人工项、在另一份里机器通过，合并后算 `passed`。

测试自己出错时（`gap` 为 `errored`），按 `failure.stage` 查，`failure.message` 与 `location` 定位：

| `stage` | 查什么 |
|--------|--------|
| `setup`、`teardown` | 环境、夹具 |
| `construct` | `types.*.construct` 与装配代码，多半漏了字段 |
| `read-before`、`read-after` | `state.*.read` |
| `call` | 实现崩溃，或返回了 `reject_signal` 没有声明的错误（确实是拒绝就补进 `reject_signal`） |
| `check` | `read` 读回来的值类型不对 |

这些都不说明实现违反了子句，不能当作“测试先红”的证据。

带条件的子句（`A ==> B`）看 `condition.branches[]`：条件的每一种成立方式（`||` 的两边各一种）
有没有场景。生成器会为每一种方式求一个场景，求不出时：

- `unexercised`：没有场景。请需求方补一个让条件成立的 `example`，或用 `--coverage` 并入检查它的手写测试；
- `unreachable`：满足所有 `require` 时条件不可能成立，多半是需求写错了；
- `contradictory`：条件成立时各子句的要求互相矛盾，是需求的错误；
- `undetermined`：测试没有留下条件成没成立的记录（条件用到操作之后的值时由测试运行时记录）。
  重跑一次；仍然没有就列给用户，不要当作已验证。

每条没有结论的子句都有 `gap`（原因代码），`summary.gaps` 是汇总：`unattributed` 让手写测试写明失败性质，`not-observable` 补
`state` / `reject_signal`，`no-binding` 写 `ops`，`not-translatable`、`quantified`、
`condition-unknown` 写手写测试并入，`no-scenario`、`condition-unexercised` 请需求方补例子。

需求的问题报告给用户，由写需求的会话修改，不要在本会话改 `.intent`。

binding 读错了字段（`read` 写成另一个存在的属性）也会表现为 failed，先核对 `read` 与 `construct` 再下结论。Go、Rust 的测试编译不过时退出码 2，输出里有编译错误。

手写测试（模拟、系统场景、浏览器测试）按子句 ID 打标签后用 `--coverage` 并入：

- JUnit XML：用例带 `<property name="intent" value="<子句 ID>"/>`（pytest 里
  `record_property("intent", "TransferSafe/debit")`；Playwright 的 annotation 类型写 `intent`）；
- 或 JSON：

  ```json
  {"kind": "intent.external_coverage", "source": "e2e",
   "results": [{"clause": "TransferSafe/debit", "test": "test_transfer", "status": "passed"}]}
  ```

  `status` 是 `passed` | `failed` | `skipped`，失败可带 `detail`。

手写测试失败时要写明是不是看到了违反，否则子句是 `blocked` / `unattributed`：JUnit 在判断出违反时加
`<property name="intent.violated" value="<子句 ID>"/>`；JSON 加 `"origin": "violation"`，
准备阶段出错写 `"origin": "error"`。

**4b. 先写测试、后实现（红灯一步）**

需求刚写好、实现还没有时，生成的测试此刻应当全部看到子句被违反：

```bash
intent accept run <file>.intent --expect fail
```

每个生成的测试都看到违反时退出码 0；否则退出码 1：

- `gate.unexpected_passes` 列出已经通过的测试：要么功能其实已存在，要么测试什么都没检查，
  要么这条规则只禁止做什么（“被钉住的不删”），什么也不做就已经满足；
- `gate.errored_tests` 列出自己出错的测试：什么也没有证明，先按第 4 步的 `stage` 表修好。

被测接口要先存在，占位写成什么也不做、正常返回（Python `pass`、Go `return nil`、Rust `Ok(())`），
不要抛异常、`panic`、`todo!()`：那样没有观察到任何行为。接口不存在时 Go、Rust 编译失败（退出码 2）。
只关心几条目标子句时，看它们的 `failure.origin` 是不是 `violation`，不看退出码。
报告的子句没有 `failure` 这个键，说明是旧版 `intent` 写的，它把测试出错也记成违反：
换新版重跑，不要拿它当红灯证据。

**5. 人工项**

对每个 manual-pending 子句：能补 `state.*` 观测的补 binding 后重跑；
真不可机检的（量词子句）写独立的手写测试并向用户说明，由用户签署确认。

## 验收标准

`intent accept run --gate strict` 退出码 0（全部子句 passed、无 pending、无 skipped、无 unexercised），
或所有剩余 pending 项已向用户交代清楚并获得确认。
