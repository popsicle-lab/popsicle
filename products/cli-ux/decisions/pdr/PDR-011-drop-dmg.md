# PDR-011 · 去掉 macOS DMG，改为 Release 归档 + 安装脚本

> **Status**: Accepted
> **Date**: 2026-12-02
> **Product**: cli-ux
> **Source-Issue**: PROJ-121（feature-spec run 01M8TECZ1HVB8CVPQGGNXFCVFV）
> **Partially-Supersedes**: PDR-003（DMG 安装 CLI）

## Context

DMG 原本是为了分发 Tauri 桌面应用 `Popsicle.app`。ADR-038 删除 Tauri 后，DMG 里只剩 `popsicle`、`intent` 与 `Install CLI.command`，
与 Release 已有的 `popsicle-<target>.tar.gz` 重复；它还依赖 Apple 签名证书，v0.10.1 的 Release 就因导入证书失败而发布不了。

## Decision

1. Release 只发布 4 个平台的二进制归档（macOS arm64 / x86_64、Linux x86_64 的 tar.gz，Windows zip），不再构建 DMG，不再做 Apple 签名。
2. `scripts/install.sh` 是唯一安装入口：默认下载最新（或 `--version` 指定的）Release 归档与 `packaging/intent-lang-pin.toml` 固定版本的
   `intent`，校验 sha256，装到 `~/.local/bin`（`--prefix` 可改），提示 PATH；`--from-source` 从源码构建。
3. 删除 `packaging/macos/`（DMG 构建、签名脚本、`Install CLI.command`）。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ReleaseInstallExposesCli`（替换 `MacosDmgInstallExposesCli`，新增 `intentOnPath`） | T-CU-0012 |

## Consequences

- Release 不再被签名证书卡住。macOS 上未签名二进制由 curl 下载，不带隔离属性，可以直接运行。

## Approval

- **Status**: Accepted
- **Approved by**: 用户（2026-12-02 选择「去掉 DMG」）
- **Approval date**: 2026-12-02
