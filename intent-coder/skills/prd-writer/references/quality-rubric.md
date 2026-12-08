# PRD 自查细则（v0.2 — 任务图范式）

逐项自查：每一项要么满足，要么在 self-check 输出里写明缺什么、怎么修；有未满足项就退回 drafting。
不打分、不设阈值——阶段能否完成看的是引擎能检查的东西（文档章节与清单、`lands_at` 落盘、门禁），
本细则是起草时对照的清单。

五个维度：完整性、清晰度、可测试性、AI 可消化度、IDD 适配度。v0.2 新增「AI 可消化度」，
检查对象从「单一 PRD 文件」扩展为「prd-overview + N 个 task 文件 + 三联体」的整体一致性。

---

## 维度 1：完整性

针对 **prd-overview** 主稿：

| 子项 | 不满足的情形 |
|------|---------|
| Core Intent（§1）一句话描述本次变更核心意图 | 缺；超 3 句 |
| Problem Statement（§2）现状 + 提议 + 影响 3 段齐全 | 每缺一段 |
| Success Metrics（§3）≥ 2 个指标且有 Measurement 列 | 每缺一项 |
| File Manifest（§4）含「新增/修改/删除 Tasks」三栏 | 缺一栏 |
| User Intents Catalog（§5）≥ 3 行（每个 task 至少 1 行） | 每个 task 缺 query 行 |
| Intent Mapping（§6）每条都有目标 intent 层 | 有条目缺归类 |
| Out of Tasks（§7）显式列出 ≥ 2 项 | 缺 |
| Risk Assessment（§8）≥ 3 项含 Affected Tasks 列 | 缺 Affected Tasks 列 |

针对 **N 份 task 文件**（每份独立检查）：

| 子项 | 不满足的情形 |
|------|---------|
| frontmatter 8 个必填字段齐全 | 每个 task 每缺 1 字段 |
| 「本 task 可解答」≥ 3 个问句 | 每个 task 每少 1 个问句 |
| 完成路径 ≥ 3 个步骤 | 每个 task 缺 |
| Related Next Tasks ≥ 1 个（叶子例外） | 缺 |

---

## 维度 2：清晰度

| 子项 | 不满足的情形 |
|------|---------|
| 无歧义陈述 | 出现「应该」「可能」「适当」「合理」「良好」等模糊词 |
| 时态用「现在时」 | 出现「将会」「会」「计划于」等未来时；出现「曾经」「之前」「originally」等历史叙事 |
| 术语来自 Domain Glossary | 未在 glossary 中出现的术语 |
| Task h1 标题是完整人话句子 | h1 形如 `# xxx 功能` / `# 实现 xxx` / `# xxx 模块` |
| 章节结构遵循 template | 缺章节或顺序错乱 |

---

## 维度 3：可测试性

| 子项 | 不满足的情形 |
|------|---------|
| 每个 task 的「可观察的成功标志」指向 <域>.intent block | 每个 task 缺 |
| Acceptance intent 落成 intent-lang 后置条件（`require` / `ensure`，必要时 `invariant`，后态用 primed `x'`） | 用自然语言模糊描述；塞入 intent-lang 不支持的时间/性能算子（within/eventually 等）（应降级到 task 成功标志） |
| Success Metrics 可量化 | 模糊指标 |
| Intent Mapping 表与 <域>.intent block 一一对应 | 有对不上的条目 |

---

## 维度 4：AI 可消化度（v0.2 新增）

> 文章 strategy 1 / 2 / 4 在 quality-rubric 中的落地。这是任务图范式的核心检查点。

| 子项 | 不满足的情形 |
|------|---------|
| **YAML frontmatter 标准化** | task 文件无 frontmatter；frontmatter 字段命名不规范 |
| **chunk 独立性**（无跨块指代） | task 内出现「如上所述」「参考前文」「上文提到」；用裸 slug 引用其它 task（应用 task_id） |
| **Query 锚点覆盖** | 每个 task 缺 query 锚点 / 锚点 < 3 个；锚点写产品术语不写用户原话 |
| **Next-query 链** | 每个非叶子 task 缺 Related Next Tasks；叶子 task 未在 frontmatter 标 `is_leaf: true` |
| **目录归类合规** | task 不在 5 个标准旅程目录之一；ID 含分类前缀（`T-onboarding-001`） |
| **元数据一致性** | frontmatter 的 journey_stage 与文件所在目录不一致；title 与 h1 不一致 |

### 关键反模式

- Task h1 = `# xxx 功能`
- Task 文件 > 250 行（硬上限）；> 150 行（软上限）
- Task 完成路径含 ≥ 3 个 if-else 分支（提示拆 task）
- 5 个旅程目录以外的自创目录（结构违规）
- tasks/README.md 缺失
- User Intents Catalog 缺整张表

---

## 维度 5：IDD 适配度

| 子项 | 不满足的情形 |
|------|---------|
| **每项「数字 / LoC / 模块名 / 风险条目」有可追溯依据** | legacy 无 cite（无 fact-ext 时整项标 `[未经事实基验证]`）；greenfield 引用 Product Brief，超出 brief 的判断标 `[假设]` / `[待验证]` 即满足 |
| **`Decision-Ref: PDR-{id}` 在 prd-overview / 每个 task 文件末尾** | 任一文件缺失（charter 第 3 条铁律，必须修） |
| **三联体一致性自检通过** | 每项失败 |
| **PDR Consequences § Task File Updates 与实际产出文件一致** | 不一致 |
| **无 charter 禁用短语**（「曾经」「originally」「we used to」「previously」「将会」） | 任一处出现（必须修） |

---

## 自查输出格式

```
🔍 prd-overview 自查 — {slug}

| 维度 | 未满足项 | 修法 |
|---|---|---|
| 完整性 | 缺 Out of Tasks 段；2 个 task 缺 Related Next Tasks | 补 §7；给 T-0002 / T-0005 补下一步 task |
| 清晰度 | 3 处「适当」类模糊词；1 处「将会」未来时 | 改成可判定的陈述、现在时 |
| 可测试性 | T-0002 的 acceptance intent 是自然语言 | 落成 `ensure state' == ...`；时间约束移到 task 成功标志 |
| AI 可消化度 | T-0003 标题「批量验证功能」是功能名 | 改成用户原话「我一次性校验一组 .intent」 |
| IDD 适配度 | T-0010 文件末尾缺 Decision-Ref | 补 `Decision-Ref: PDR-0042` |
```

全部满足 → `pass`；有未满足项 → `refine`。

---

## Charter Compliance 硬约束（出现一次必须修）

- 任一文件缺 `Decision-Ref: PDR-XXXX`
- 出现 charter 禁用短语（「曾经」「originally」「previously」「we used to」）
- Tasks 目录出现第 6 个非标准子目录

这些是 charter 硬约束的直接落地，必须修。
