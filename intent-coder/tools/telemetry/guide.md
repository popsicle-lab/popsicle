# telemetry 使用指南（Agent）

> **Tool**: `popsicle tool run telemetry …` | **fail-open** | 不进 doc check / pipeline gate

Agent 在任意已 `popsicle init` 的项目中，**先读本 guide**，再调用 record/report。

```bash
popsicle tool run telemetry action=guide
```

---

## 何时用

| 场景 | action | 说明 |
|------|--------|------|
| 读本文 | `guide` | 打印本文件 |
| LLM 调用后 | `record` | `span=gen_ai.chat` |
| 重大分支 | `record` | `span=popsicle.decision` |
| 看 run 耗时/质量 | `report` | `run=<run_id>` 或 `limit=N` |
| 上云 / 诊断 | `flush` / `status` | 需 OTLP 配置 |

## 每个 pipeline stage

1. **工作中**：至少一次 `gen_ai.chat`（含 model、token 估算）；`doc check` 通过前完成。
2. **`doc check` 通过后**（JSON 含 `telemetry_gen_ai_hint`）：若工作中未打 `gen_ai.chat`，按它补打。
   不再有自评分：阶段质量来自引擎执行的检查结果（`pipeline status` 的 `checks`）。
3. **重大分支**：`popsicle.decision` + 简短 `summary`（≤120 字，不含 prompt/thinking 全文）。

编排 span（`issue start`、`stage complete`、`doc create`、`doc check`）**自动**写入，勿重复上报。

## 命令模板

```bash
# 0) 不确定参数时
popsicle tool run telemetry action=guide

# 1) LLM 调用（stage 工作中）
popsicle tool run telemetry action=record span=gen_ai.chat \
  run=<run_id> doc=<doc_id> \
  model=<model> temperature=<t> \
  input_tokens=<n> output_tokens=<n> format=json --format json

# 2) 关键决策
popsicle tool run telemetry action=record span=popsicle.decision \
  run=<run_id> summary="选用 feature-delivery" format=json --format json

# 3) run 聚合报告
popsicle tool run telemetry action=report run=<run_id> format=json --format json
popsicle tool run telemetry action=report limit=10 format=json --format json
```

## Span 速查

### 自动 span（无需 Agent）

| span | 触发 |
|------|------|
| `popsicle.run.start` | `issue start` |
| `popsicle.stage.complete` | `pipeline stage complete` |
| `popsicle.doc.create` | `doc create` |
| `popsicle.doc.check` | `doc check` |
| `popsicle.check` | `stage complete` 的每个门禁检查；`popsicle.check.outcome` 为 `executed` 或 `reused`，`popsicle.check.saved_s` 是沿用省下的原耗时 |

公共属性：`popsicle.run_id`、`popsicle.trace_id`（= run_id）、`popsicle.issue_key`、`popsicle.pipeline`、`popsicle.skill`、`popsicle.duration_ms`。

### Agent 显式 span

| span | 建议属性 |
|------|----------|
| `gen_ai.chat` | `model`, `temperature`, `input_tokens`, `output_tokens`, `doc` |
| `popsicle.decision` | `summary` |

## 约束

- **fail-open**：telemetry 失败不影响 stage / doc check。
- 只接受上表两个 Agent span；其他名字（包括已删除的 `popsicle.run.score`）报错、不入库。
- `gen_ai.chat` 的 `model` 必须是实际使用的模型 id，不能是 `<model>` 这样的占位符。
- 不要把 trace 写进 artifact frontmatter（WAL 旁路已足够）。
- 数据：工作目录状态库 `state.db` 的 `telemetry_events` 表（不在项目仓库里）。
- **不存** prompt / response / thinking 全文；`popsicle.decision.summary` 仅结构化摘要。
- `action=report` 的 `agent_coverage.gaps` 列出已通过 doc 但缺 Agent span 的 stage-doc，供 weekly 巡检。

## 不要

- 不要因 telemetry 失败而中断 stage / doc check。
- 不要重复上报已自动 emit 的编排事件。
