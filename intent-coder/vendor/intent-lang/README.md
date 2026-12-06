# intent-lang 自带的技能（原样分发）

这里的 `SKILL.md` 原样取自 intent-lang 仓库的 `.agents/skills/`，版本与 `popsicle doctor` 检查的
`intent` 版本一致。popsicle 的技能（`intent-spec-writer`、`acceptance-verifier`、`fact-extractor`）
只写 popsicle 的约定（读哪些上游产物、文件放哪、阶段文档怎么记），语法与方法一律以这里为准，不复述。

| 技能 | popsicle 中的封装 |
|---|---|
| `write-intent` | `intent-spec-writer` |
| `implement-testspec` | `acceptance-verifier` |
| `extract-facts` | `fact-extractor` |

更新：在 intent-lang 发版后把三份 `SKILL.md` 复制过来，并改下面的版本行。

intent-lang: 0.4.0 (44d5fab)
