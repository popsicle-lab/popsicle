# Popsicle

[English](README.md) · **简体中文** | [下载](https://github.com/popsicle-lab/popsicle/releases/latest) · [MIT](LICENSE) · [![持续集成](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml/badge.svg)](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml)

**AI 编程助手说「改好了」。到底跑了哪些检查，结果如何？**

Popsicle 是一套在本地运行的命令行工具和网页工作台，让开发者和 AI 编程助手按同一套标准交付。
它告诉你下一步要交付什么，在阶段结束前运行项目的检查，并把结果留给评审者。
你可以继续用熟悉的编程助手，也可以自己操作。Popsicle 不运行大模型，也不需要注册云服务账号。

[快速开始](#快速开始) · [到底检查什么](#到底检查什么) · [网页导览](docs/web-ui.zh-CN.md) · [选择工作流](#选择工作流) · [命令参考](intent-coder/guides/commands.md)

![Popsicle 首页（示例商店）：一个问题等人决定，五张工单进行中，构建机上有一个检查在排队](docs/images/zh-CN/home.png)

**没有订单时，导出的 CSV 还要不要表头？** 重写后的导出程序运行成功，生成的文件却是零字节。
下游导入程序读不了，因为它需要一行表头：`order_id,total`。

用 Popsicle，你可以把这个决定写进 Git，给编程助手一个明确的验收样例，再把对应测试设为交付条件。
下次换人维护导出程序，不用翻聊天记录，也能查到这行表头为什么不能省、怎么验证它还在。

## 快速开始

### 安装

**macOS**（Apple Silicon 或 Intel）和 **Linux x86-64**：

```bash
curl -fsSL https://raw.githubusercontent.com/popsicle-lab/popsicle/main/scripts/install.sh | bash
export PATH="$HOME/.local/bin:$PATH"
popsicle --version
```

[安装脚本](scripts/install.sh) 校验 SHA-256 后，把 `popsicle` 和[指定版本的 `intent`](packaging/intent-lang-pin.toml)
装到 `~/.local/bin`。发布版已内置网页界面和工作流模板。

- **Windows x64 或 Linux ARM64：** 下载对应平台的 [Popsicle 压缩包](https://github.com/popsicle-lab/popsicle/releases/latest)和 [intent 可执行文件](https://github.com/popsicle-lab/intent-lang/releases)，确保能在 `PATH` 中找到 `popsicle` 和 `intent`。
- **从源码安装：** 安装 Rust 后，在本仓库运行 `scripts/install.sh --from-source`。需要网页界面时，请先装好 npm。

### 发起第一次改动

在一个全新的 Git 仓库里试试上面的 CSV 例子。用**工单（issue）** 描述要做的改动，
用**流水线（pipeline）** 规定要经过哪些阶段。`issue start` 会启动一次**运行（run）**，在网页和终端都能跟进。

```bash
git init -q popsicle-demo && cd popsicle-demo
popsicle init
mkdir -p products/reports
popsicle doctor --format json

popsicle issue create --type technical --product reports \
  --pipeline feature-spec --title "没有订单时，导出的 CSV 仍保留表头"
popsicle issue start PROJ-1
popsicle ui
```

在浏览器里打开 **Runs（运行记录）**，你会看到 `PROJ-1` 停在 [`feature-spec`](intent-coder/pipelines/feature-spec.pipeline.yaml)
三个阶段中的第一站 `prd`（产品需求）。这时先定清楚导出程序该怎么做，还不用写代码。在已有工作区里，请用 `issue create` 实际返回的编号。

`init` 会创建 `.popsicle/project.yaml`，并更新 `AGENTS.md` 里的受管区块。
`products/reports` 是示例产品的目录。首次运行 `doctor` 看到 `checks_unbound` 很正常：
新工作区还不知道该用什么命令跑你项目里的测试。

**想交给编程助手试试？** 在编辑器中打开示例仓库，把这段话发给它：

> 先读 AGENTS.md，接着处理 PROJ-1。没有订单时，CSV 只能有一行表头 `order_id,total`。
> 用 `popsicle pipeline next` 查清需要交付哪些文件，起草决策记录和验收样例，然后停下来等我评审。

<details>
<summary>不用编程助手，自己在终端试试：什么情况会卡在第一阶段？</summary>

如果还没交给编程助手，可以自己走这一步。把 `RUN_ID` 换成 `issue start` 输出的 `run_id`：

```bash
popsicle pipeline next --run RUN_ID --format json
popsicle doc create prd-writer --title "空报表的 CSV 格式" --run RUN_ID
popsicle doc check doc-1 --format json
```

最后一条命令**应该失败**，返回 `status: failed`。`doc-1` 是这个新工作区的第一份文档。
根据 `guard_failures` 找出必填章节和检查清单，在 `file_path` 指向的文件里补齐内容、替换占位符，再运行 `doc check`。

再看 `pipeline next` 中的 `lands_at`。这个阶段还要求把产品决策记录写进仓库，
例如 `products/reports/decisions/pdr/PDR-001-empty-report.md`。只把阶段文档写合格，仍然不能完成这个阶段。

</details>

## 到底检查什么

**意图驱动开发（Intent-Driven Development，IDD）** 的出发点很简单：工单会关掉，需求还在。
把用户需要的行为、当时做决定的理由和验证方法留在代码旁边，下一次改动就有据可依。

| 你关心的问题 | Popsicle 怎么做 |
|---|---|
| 需求本身有没有矛盾？ | 规约工作流把用户任务落实为决策记录和可检查的 `.intent` 规则。[intent-lang](https://github.com/popsicle-lab/intent-lang) 用 Z3 检查已建模的规则是否自洽。 |
| 测试真能发现问题吗？ | 交付从 `red` 阶段开始：绑定 `accept-red` 后，popsicle 逐条确认新行为在**实现之前**确实不符合，之后再确认同样这几条转绿。 |
| 实现符合需求吗？ | 交付工作流运行项目的 `unit` 和 `accept` 检查。拿 CSV 来说，测试要核对表头和数据行数，不能只看退出码。 |
| 评审时去哪里核实？ | `pipeline status` 能查到检查项、执行命令、退出码和对应提交。人工审批与机器检查相互独立，即使选择 `auto`，失败的检查也不会变成通过。 |

**规则自洽，不代表代码正确。** 实现是否符合规则要靠测试，规则有没有漏掉关键场景还得靠人判断。
有 Git 基线时，Popsicle 也会核对改动范围：交付流程不能改 `products/**/*.intent` 里的需求，
规约流程不能改 `*.intent.bind.toml` 里的验收绑定。

### 顺着一条规则看源码

本仓库也用 Popsicle 开发。如果某个阶段要求把文件写进仓库（`lands_at`），只在进度里说「已记录决策」是不够的。
对应的规约里有这样一行：

```text
require landed: s.landed == s.declared else reject
```

意思是：阶段要求交付的文件必须全部到位。有 Git 基线时，拿上一次运行留下的决策记录充数也不行。
从用户提出需求到测试验证行为，可以这样一路追下去：

[用户任务](products/cli-ux/tasks/daily-ops/T-CU-0026-stage-complete-landed-artifacts.md) →
[决策理由](products/cli-ux/decisions/pdr/PDR-014-stage-completion-machine-checkable.md) →
[形式化规则](products/cli-ux/intents/acceptance.intent#L440-L445) →
[回归测试](crates/cli-ux/tests/local_workspace.rs#L1348-L1388)

### 承诺了什么，验过没有

产品页把需求和检查记录放在一起看。每条规则都会标明**成立**、**曾经成立**、**违反**、**未证明**还是**没有证据**；只有在你现在检出的内容上验过的才算成立。

![示例商店的产品页：多数规则成立，一条护栏还没证明，「退款」还没有任何承诺](docs/images/zh-CN/product-map.png)

图里「发货」的操作已经验过，「取消的订单不会发货」这条规则还没有验收证据，「退款」则还没有人承诺过什么。
其他页面见[网页导览](docs/web-ui.zh-CN.md)。

## 选择工作流

从手上的问题选起：修一个回归，不必重走整套产品设计流程。

| 你要做什么 | 选哪条流水线 |
|---|---|
| 修复回归，恢复已知行为 | [`fix-regression`](intent-coder/pipelines/fix-regression.pipeline.yaml)：复现、修复、验证 |
| 给已有产品加功能 | 先用 [`feature-spec`](intent-coder/pipelines/feature-spec.pipeline.yaml) 定需求，再单独启动 [`feature-delivery`](intent-coder/pipelines/feature-delivery.pipeline.yaml) 实现并验收 |
| 从零开始做产品 | [`product-greenfield-spec`](intent-coder/pipelines/product-greenfield-spec.pipeline.yaml)：把产品构想拆成任务和规则 |
| 迁移老系统 | 仓库先跑一次 [`migration-bootstrap`](intent-coder/pipelines/migration-bootstrap.pipeline.yaml)，需要保留原有行为时，用 [`migration-preserve`](intent-coder/pipelines/migration-preserve.pipeline.yaml) 逐个模块对比新旧输出 |

### 接入项目里的测试

在实际项目中，把流水线需要的检查项绑定到 `.popsicle/project.yaml` 里的具体命令。
例如，项目的 Makefile 已经提供这两个目标，就可以这样配置 `fix-regression`：

```yaml
checks:
  unit: {run: "make test"}
  accept: {run: "make acceptance"}
  accept-red: {skip: "还没有验收绑定"}
```

`accept-red` 用在第一个阶段 `red`：先证明新测试在修复之前确实会失败。它读 intent-lang 的验收报告，需要 intent-lang 0.7.0 或更新版本：
新版能分清是真的看到行为不对，还是测试自己没跑成，只有前者才算。项目还没有这类报告时，先写明理由跳过。

`pipeline next` 列出当前阶段的指南、模板和检查项，`pipeline stage complete` 实际运行检查。用到的检查项如果没绑定，阶段就无法完成。
规约校验、验收报告和显式注明跳过原因的写法见[检查项配置](intent-coder/guides/commands.md#named-checks-gates)。

检查结果还可以[在同一提交上复用](intent-coder/guides/commands.md#named-checks-gates)；耗时的检查可以放进[后台队列](intent-coder/guides/commands.md#queuepdr-020)，关掉终端也不中断，
或者交给 [GitHub Actions 执行](intent-coder/guides/commands.md#mainline-and-external-evidencepdr-025)。

逐个阶段完成后，用 `popsicle pipeline status --run <id>` 确认 `run_status: completed`，再用 `popsicle issue close <key>` 关闭工单。

### 跨会话协作

- **先看下一步做什么。** `popsicle next` 给出现在能做的工单；做不了的，会写明在等什么。
- **几张工单一起交付。** 建一个[议题](intent-coder/guides/commands.md#topic-dependencies-and-nextpdr-023)，它们共用一个 worktree、一条分支，最后只验收一次。议题没关闭之前，随时可以用 `popsicle topic add` 追加工单。`popsicle next` 会一直跟到议题验收、推送并合并为止。
- **该人定的留给人。** 编程助手用 `popsicle decision ask` 提问，受影响的工单会一直等到有人回答。
- **确认真的做完了。** `popsicle wrapup <key>` 核对有没有没推送的提交、没回答的问题，以及 PR 是否已合并。
- **接手别人的工作。** 用 `popsicle run note` 留下进展，下一位用 `popsicle context` 查看正在做什么、最近的结论和遗留问题。
- **让多个助手并行工作。** 先提交 `.popsicle/project.yaml`，再用 `popsicle issue start <key> --worktree` 为每张工单创建独立的工作树。每个助手开一个[会话](intent-coder/guides/commands.md#sessionadr-035)，认领阶段后其他会话不能抢先完成它。
- **分开存放产品资料和过程记录。** 任务、需求、决策放在 `products/`。本机工作区 ID 相同的检出目录共享 `~/.popsicle/workspaces/` 下的运行状态和检查证据。[跨机器协作](intent-coder/guides/commands.md#team-modeadr-042)需要单独的团队服务端。`popsicle cache` 列出本机的占用，只清理能重新生成的内容，不删记录。
- **接入自己的工具。** 脚本可以读 `--format json` 的输出；也可以用 `popsicle serve` 启动网页工作台所用的[本地 HTTP API](crates/api-spec/openapi.yaml)。

## 深入了解与参与

用 `popsicle guide commands`、`popsicle guide pipelines` 和 `popsicle guide skills` 查看当前版本的命令、流水线和技能。
内置的 [intent-coder](intent-coder/README.md) 收录了工作流定义、操作指南和模板。

有哪种开发场景还用得不顺手？欢迎带着具体例子[提一个 Issue](https://github.com/popsicle-lab/popsicle/issues/new)。
想在本地构建、测试或参与开发，请看[贡献指南](CONTRIBUTING.md)。
