//! Human-facing CLI strings keyed by [`project_config::AgentLanguage`].

use crate::project_config::AgentLanguage;

pub fn global_flags(lang: AgentLanguage) -> &'static str {
    match lang {
        AgentLanguage::ZhCn => {
            "--format json | --project <path>（任意命令）；环境变量 POPSICLE_PROJECT"
        }
        AgentLanguage::En => "--format json | --project <path> (any command); env POPSICLE_PROJECT",
    }
}

pub fn help_next(lang: AgentLanguage) -> &'static str {
    match lang {
        AgentLanguage::ZhCn => "popsicle doctor --format json",
        AgentLanguage::En => "popsicle doctor --format json",
    }
}

pub fn issue_create_next(lang: AgentLanguage, key: &str) -> String {
    match lang {
        AgentLanguage::ZhCn => format!("popsicle issue show {key} --format json"),
        AgentLanguage::En => format!("popsicle issue start {key}"),
    }
}

/// How to relate a new issue to others that write in the same place.
pub fn relate_overlaps(key: &str, overlaps: &[crate::workspace::Overlap]) -> String {
    let one = |o: &crate::workspace::Overlap| {
        let together = match (&o.topic, o.started) {
            (Some(topic), _) => format!("`popsicle topic add {topic} --issue {key}`, or "),
            (None, false) => format!(
                "`popsicle topic create \"<title>\" --issues {},{key}`, or ",
                o.issue
            ),
            // It has a directory of its own by now.
            (None, true) => String::new(),
        };
        format!(
            "{} ({}) writes {} too: {together}`popsicle issue depend {key} --on {}`",
            o.issue,
            o.title,
            o.paths.join(", "),
            o.issue
        )
    };
    let all: Vec<String> = overlaps.iter().map(one).collect();
    format!(
        "{}. In one topic none is done until all pass; leave them apart when neither needs the other",
        all.join("; ")
    )
}

pub fn issue_show_next(lang: AgentLanguage, key: &str) -> String {
    match lang {
        AgentLanguage::ZhCn => format!("popsicle issue start {key}"),
        AgentLanguage::En => format!("popsicle issue start {key}"),
    }
}

pub fn issue_list_next(lang: AgentLanguage) -> &'static str {
    match lang {
        AgentLanguage::ZhCn => "popsicle issue show <key> --format json",
        AgentLanguage::En => "popsicle issue show <key>",
    }
}

pub fn init_issue_create_hint(lang: AgentLanguage) -> &'static str {
    match lang {
        AgentLanguage::ZhCn => {
            "popsicle issue create --type <product|technical|bug|idea> --title \"<简体中文标题>\" --product <产品> [--pipeline <名称>]"
        }
        AgentLanguage::En => {
            "popsicle issue create --type <product|technical|bug|idea> --title \"<title>\" --product <id> [--pipeline <name>]"
        }
    }
}

pub fn command_usage(lang: AgentLanguage) -> &'static [&'static str] {
    match lang {
        AgentLanguage::ZhCn => COMMAND_USAGE_ZH,
        AgentLanguage::En => COMMAND_USAGE_EN,
    }
}

const COMMAND_USAGE_EN: &[&str] = &[
    "popsicle init",
    "popsicle doctor [--format json]",
    "popsicle issue create --type <product|technical|bug|idea> --title \"<t>\" --product <id> [--pipeline <name>] [--scope <glob,...>] [--topic <topic>] [--after <KEY,...>]",
    "popsicle issue list",
    "popsicle issue show <key>",
    "popsicle issue start <key> [--product <id>] [--pipeline <name>] [--worktree [--path <dir>]]",
    "popsicle issue close <key>",
    "popsicle issue edit <key> [--title <t>] [--description <d>] [--priority <p>] [--scope <glob,...>]",
    "popsicle issue link <key> --tasks T1,T2 [--replace] [--drop-proposed]",
    "popsicle pipeline status --run <run_id>",
    "popsicle pipeline next --run <run_id>",
    "popsicle pipeline read --run <run_id> [--skill <s>] [--doc <file>] [--section <title>]",
    "popsicle pipeline stage complete <stage> --run <run_id> [--confirm] [--no-reuse] [--wait]",
    "popsicle doc create <skill> --title \"<t>\" --run <run_id>",
    "popsicle doc list [--run <run_id>]",
    "popsicle doc show <doc_id>",
    "popsicle doc check <doc_id>",
    "popsicle tool run <tool> key=value ...  # intent-validate path=products; telemetry action=guide; mermaid-diagram action=guide",
    "popsicle admin sync-project-config [--workspace <path>]",
    "popsicle admin checkpoint [--workspace <path>]",
    "popsicle session start [--label <name>]",
    "popsicle session list",
    "popsicle session end [--session <id>]",
    "popsicle pipeline claim --run <run_id> --stage <stage>",
    "popsicle pipeline release --run <run_id> --stage <stage>",
    "popsicle product pin <product> [--sha <commit>]",
    "popsicle product map [<product>]",
    "popsicle product traces <product>",
    "popsicle product changes <product> [--base <commit>] [--head <commit>] [--run <run_id>] [--lang en|zh-cn]",
    "popsicle context [--product <p>] [--format md|json]",
    "popsicle serve [--port <p>] [--open]",
    "popsicle team connect <url> [--token <t>] | status | sync | resolve <path> --keep mine|theirs | disconnect",
    "popsicle machine register [--name <n>] | list [--local|--cached] | add|remove --ssh <alias> | confirm --ssh <alias> --identity <id> | show | rename <new-name> | link | unlink | pause [--reason <r>] | resume | retire [--reason <r>] | configure [--slots <n>] [--role <a,b>] [--tool <a,b>] | executor add|remove <name> | pool add|remove <pool> | fit <check>",
    "popsicle pack list | install <directory|git-url> [--ref <r>] | use <pack>[@<version>] [--issue <KEY>] | update <pack> | remove <pack>@<version>",
    "popsicle next [--topic <topic>] [--product <p>]",
    "popsicle check run <check> --out <dir> [--product <p>] [--base <commit>] | delegate|results <check> --run <run_id> | --topic <topic>",
    "popsicle mainline",
    "popsicle decision ask <question> [--issue A,B] [--option <text>]... | list | show|resume <id> | answer <id> --option <n>|--other <text> --by <who> | shelve <id> --reason <text> --until <text>|--until-issue <KEY>",
    "popsicle events [--since <n>] [--wait <seconds>] [--mainline]",
    "popsicle wrapup <KEY|topic>",
    "popsicle metrics [--days <n>] [--product <p>] | metrics packs",
    "popsicle problem <run_id> --check <check> --out <dir>",
    "popsicle topic create <title> [--issues A,B] | list | show <topic> | add|remove <topic> --issue <KEY> | verify <topic> [--wait] | close <topic>",
    "popsicle issue depend <key> --on A,B [--remove]",
    "popsicle worktree list | take --run <run_id>",
    "popsicle queue list [--limit <n>] [--local|--cached] | show <job> | wait <job> [--timeout <seconds>] | cancel <job> | retry <job>",
    "popsicle cache | cache clean [--dry-run]",
    "popsicle run note --run <run_id> <text>",
    "popsicle project list",
    "popsicle project add <path> [--name <name>]",
    "popsicle project use <name|path>",
    "popsicle project remove <name> [--purge]",
    "popsicle project current",
    "popsicle ui [--project <path>]",
];

const COMMAND_USAGE_ZH: &[&str] = &[
    "popsicle init",
    "popsicle doctor [--format json]",
    "popsicle issue create --type <product|technical|bug|idea> --title \"<标题>\" --product <产品> [--pipeline <名称>] [--scope <glob,...>] [--topic <议题>] [--after <KEY,...>]",
    "popsicle issue list",
    "popsicle issue show <key>",
    "popsicle issue start <key> [--product <产品>] [--pipeline <名称>] [--worktree [--path <目录>]]",
    "popsicle issue close <key>",
    "popsicle issue edit <key> [--title <t>] [--description <d>] [--priority <p>] [--scope <glob,...>]",
    "popsicle issue link <key> --tasks T1,T2 [--replace] [--drop-proposed]",
    "popsicle pipeline status --run <run_id>",
    "popsicle pipeline next --run <run_id>",
    "popsicle pipeline read --run <run_id> [--skill <s>] [--doc <file>] [--section <title>]",
    "popsicle pipeline stage complete <stage> --run <run_id> [--confirm] [--no-reuse] [--wait]",
    "popsicle doc create <skill> --title \"<标题>\" --run <run_id>",
    "popsicle doc list [--run <run_id>]",
    "popsicle doc show <doc_id>",
    "popsicle doc check <doc_id>",
    "popsicle tool run <tool> key=value ...  # intent-validate path=products; telemetry action=guide; mermaid-diagram action=guide",
    "popsicle admin sync-project-config [--workspace <path>]",
    "popsicle admin checkpoint [--workspace <path>]",
    "popsicle session start [--label <name>]",
    "popsicle session list",
    "popsicle session end [--session <id>]",
    "popsicle pipeline claim --run <run_id> --stage <stage>",
    "popsicle pipeline release --run <run_id> --stage <stage>",
    "popsicle product pin <product> [--sha <commit>]",
    "popsicle product changes <product> [--base <commit>] [--head <commit>] [--run <run_id>] [--lang en|zh-cn]",
    "popsicle context [--product <p>] [--format md|json]",
    "popsicle serve [--port <p>] [--open]",
    "popsicle team connect <url> [--token <t>] | status | sync | resolve <path> --keep mine|theirs | disconnect",
    "popsicle machine register [--name <n>] | list [--local|--cached] | add|remove --ssh <alias> | confirm --ssh <alias> --identity <id> | show | rename <new-name> | link | unlink | pause [--reason <r>] | resume | retire [--reason <r>] | configure [--slots <n>] [--role <a,b>] [--tool <a,b>] | executor add|remove <name> | pool add|remove <pool> | fit <check>",
    "popsicle pack list | install <directory|git-url> [--ref <r>] | use <pack>[@<version>] [--issue <KEY>] | update <pack> | remove <pack>@<version>",
    "popsicle next [--topic <topic>] [--product <p>]",
    "popsicle topic create <title> [--issues A,B] | list | show <topic> | add|remove <topic> --issue <KEY> | verify <topic> [--wait] | close <topic>",
    "popsicle issue depend <key> --on A,B [--remove]",
    "popsicle worktree list | take --run <run_id>",
    "popsicle queue list [--limit <n>] [--local|--cached] | show <job> | wait <job> [--timeout <seconds>] | cancel <job> | retry <job>",
    "popsicle cache | cache clean [--dry-run]",
    "popsicle run note --run <run_id> <text>",
    "popsicle project list",
    "popsicle project add <path> [--name <名称>]",
    "popsicle project use <名称|路径>",
    "popsicle project remove <名称> [--purge]",
    "popsicle project current",
    "popsicle ui [--project <path>]",
];
