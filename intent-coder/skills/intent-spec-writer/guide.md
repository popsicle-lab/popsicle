# intent-spec-writer 指南（popsicle 约定）

方法见 `vendor/intent-lang/write-intent/SKILL.md`，这里只写 popsicle 的约定。

## 文件布局：按业务域

- 一个业务域（一个聚合及其操作）一个文件：`products/<产品>/intents/<域>.intent`。目标、操作、例子写在同一个文件。
- 文件名与本体对象、代码里的聚合包、验收绑定文件同名，便于对照。
- 没有特殊文件名；一个产品的意图就是 `intents/` 下全部 `.intent` 文件（含子目录），按目录检查。
- 共享的领域类型只声明一次：有本体的项目从生成的概念模块导入，否则放在 `intents/concepts/<名字>.intent`。

## 引用的写法

`<产品>/<域>#<Intent>[/<子句标签>]`，例如 `catalog/product#UpdateProduct/editor`。
task 的 `related_intents`、决策文档的影响清单、验收行都用这个写法；交付流水线启动时引擎会用 `intent symbols` 解析它们。

## 边界

规约类流水线声明了 `boundary: spec`：本 run 改了任何 `*.intent.bind.toml`，阶段完成会被引擎拒绝。验收绑定由交付 run 的 `acceptance-verifier` 写。

## 红灯在交付阶段

规约 run 不能写绑定，所以红灯不在这里做：交付流水线的第一个阶段 `red` 先写绑定，再由引擎按子句确认新行为此刻确实不符合。
写子句时就想好它要能被违反：如果现有实现已经满足，红灯会列出它“已经成立”，要么功能已存在、该走 `doc-retro-spec`，
要么子句没有约束到新行为，需要收紧。

## 改写已有的 intent

改名、合并、拆分都要在规约记录里给出旧名到新位置的对照，并同步改 task 的 `related_intents` 与 goal 的 `realized_by`。旧文件在同一个改动里删除，不留空壳。
