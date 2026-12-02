---
task_id: T-CU-0012
slug: install-from-release
title: "我从 GitHub Release 安装 popsicle 与 intent 并能在终端运行"
journey_stage: onboarding
audience: ["end-user", "maintainer"]
task_type: 操作指南
decision_ref: PDR-011
last_updated: 2026-12-02
last_verified: 2026-12-02
intent_kind: configure
involved_features: ["scripts/install.sh", "release archives", "intent-lang pin", "PATH"]
prerequisites:
  - "macOS（arm64 / x86_64）或 Linux x86_64，有 curl"
limits:
  - "Windows 下载 Release 的 zip 手动放到 PATH；不做代码签名与公证"
related_intents:
  - "cli-ux/acceptance#ReleaseInstallExposesCli"
related_next_tasks:
  - T-CU-0011
  - T-CU-0010
fact_cite:
  - "scripts/install.sh"
  - "packaging/intent-lang-pin.toml"
---

# 我从 GitHub Release 安装 popsicle 与 intent 并能在终端运行

## 本 task 可解答

- "怎么安装 popsicle？"
- "intent 要单独装吗？"
- "装完后终端找不到 popsicle 怎么办？"

## 前提与限制

Release 为每个平台发布 `popsicle-<target>.tar.gz`（网页 UI 与 intent-coder 都在二进制里）。`scripts/install.sh` 选对应平台的归档，
并按 `packaging/intent-lang-pin.toml` 安装固定版本的 `intent`，两者都校验 sha256。

## 完成路径

1. `curl -fsSL https://raw.githubusercontent.com/popsicle-lab/popsicle/main/scripts/install.sh | bash`
   （或在克隆的仓库里 `scripts/install.sh`）；默认装最新 Release 到 `~/.local/bin`，`--version vX.Y.Z` 指定版本，`--prefix` 改目录。
2. 脚本在 `~/.local/bin` 不在 `PATH` 时提示要加的那一行；新开终端后 `popsicle --version`、`intent --version`。
3. `popsicle doctor --format json` 返回 `status: ok`。
4. 在空目录 `popsicle init`（见 T-CU-0011）。
5. 从源码安装：`scripts/install.sh --from-source`（需要 Rust 与 Node，先构建网页 UI）。

## 可观察的成功标志

- `which popsicle`、`which intent` 指向 `~/.local/bin`（或 `--prefix`）。
- `doctor` 返回 `status: ok`。

形式化定义：[`acceptance.intent#ReleaseInstallExposesCli`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0011 - 在新目录 init 并获得 intent-coder 模块](T-CU-0011-init-embedded-intent-coder.md)**
- **[T-CU-0010 - 在网页里切换 workspace](T-CU-0010-ui-open-project-recents.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
