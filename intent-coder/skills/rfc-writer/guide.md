# rfc-writer 使用指南

把 `arch-debate` 的 `rfc-draft` 打磨成可落地的技术设计三件套。是产品侧 `prd-writer`
的技术侧对称体——`prd-writer` 产「PRD + acceptance 种子 + PDR 骨架」，`rfc-writer` 产
「RFC + contracts 种子 + ADR 骨架」。

RFC § Proposed Design **至少 1 张** Mermaid 图。先调 tool：

```bash
popsicle tool run mermaid-diagram action=guide
popsicle tool run mermaid-diagram action=scaffold type=architecture title="<RFC 标题>"
# 或 type=sequence
popsicle tool run mermaid-diagram action=validate path=<rfc.md>
```

## 三件套

| Artifact | 对称的产品侧 | 角色 |
|---|---|---|
| **RFC**（`{slug}.rfc.md`）| prd-overview | 技术设计全文 + ARCHITECTURE.md 增量清单 |
| **contracts 种子**（`{slug}.<域>.intent`）| acceptance 种子 | goal 块，`[Awaiting ADR]` 状态 |
| **ADR 骨架**（`ADR-{id}-{slug}.md`）| PDR 骨架 | 一个核心技术决策，Status: Proposed |

## 在 Phase 3 链条里的位置

```
arch-debate →（rfc-draft）→ rfc-writer →（RFC + ADR 骨架 + contracts 种子）→
adr-writer（固化 ADR + 解锁 contracts）→ intent-spec-writer（收紧）→ intent-check 门禁（Z3 闸）
```

rfc-writer **产骨架、不固化决策**。ADR 的 Proposed→Accepted 由 adr-writer 把关；
contracts 种子的 `[Awaiting ADR]` 解锁也由 adr-writer 触发。

## 三条要点

1. **逐项自查**：四个维度（完整性 / 清晰度 / 可验证性 / IDD 适配度）逐项核对，
   有未满足项退回 drafting；不打分。
2. **contracts 种子必须能 `intent check`**：用 `goal "..." { rationale / stakeholder /
   measure }` 声明意图，0 VC。技术细节（协议/字段/版本）放注释。
3. **D2 红线**：性能/时延/容量/QPS **不进** contracts 种子——它们是 RFC § Quality
   Attributes 里的 NFR 目标，由压测/SLO 守护。intent-lang 不验时间。

## 上游含【模拟输入】

arch-debate 在无人值守时代拟的回复标 `【模拟输入】`。依赖它的设计照常写，但在 RFC 与 ADR 骨架里列为「待用户复核」，
ADR 保持 `Proposed`。

## 阶段完成之后

阶段完成时引擎只核对 RFC 已由本 run 写进 `products/<p>/proposals/<lifecycle>/RFC-NNNN-{slug}.md`（`lands_at`）。其余落地步骤：

1. **ADR 固化**：把 ADR 骨架交给 adr-writer，审批后 Status 改 Accepted、写进 `products/<p>/decisions/adr/`——此后永不修改（charter 铁律）。
   ADR 的 `Related RFC` 指向持久的 `RFC-NNNN` 相对路径（不是 doc-N）；RFC 随之移到 `proposals/accepted/`，与 ADR 双向回链。
2. **解锁 contracts 种子**：ADR Accepted 后，adr-writer 把 `[Awaiting ADR-XXXX]` 解锁，交 intent-spec-writer 收紧。
3. **ARCHITECTURE.md 合并**：按 RFC § File Manifest 把增量合并进 `products/<p>/ARCHITECTURE.md`，引用 `ADR-{id}`。
4. **跨产品决策**：仓库级决策（共享 crate 归属、gRPC 契约约定、包结构沿用）写进 `docs/decisions/{adr,pdr}/ADR-G-NNNN`（#16）。
5. **intent-check 门禁**：contracts 收紧合并后过 Z3 闸。

## 与 charter 的关系

- ADR 骨架的 § Intent Impact 必须声明影响哪层 intent（CI 拒缺项）。
- 触及 charter「四条铁律」/「Layer Map」的决策不能写进普通 ADR——标为 **CADR 候选**，
  先走 charter 修订流程。
- RFC § File Manifest 与 ADR § Consequences 必须镜像一致（CI 可 grep 文件路径校验）。
