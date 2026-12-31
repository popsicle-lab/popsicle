use std::fmt::Write as _;
use std::io::Write as _;

use cli_ux::{
    parse_cli, run_command, run_command_stateless, CliError, Command, CommandResponse,
    OutputFormat, WorkspaceDomain,
};

fn print_response(response: CommandResponse, format: OutputFormat) {
    let mut buf = String::new();
    if matches!(format, OutputFormat::Json) {
        let _ = writeln!(buf, "{}", cli_ux::exec::response_json(&response));
    } else if let Some(md) = response.fields.get("markdown") {
        // `guide`: the reference itself, not key/value lines.
        let _ = write!(buf, "{md}");
    } else if let Some(text) = cli_ux::machine::text(&response)
        .or_else(|| cli_ux::queue::text(&response))
        .or_else(|| cli_ux::cache::text(&response))
        .or_else(|| cli_ux::packs::text(&response))
        .or_else(|| cli_ux::work_order::text(&response))
        .or_else(|| cli_ux::topic_cli::text(&response))
        .or_else(|| cli_ux::check_cli::text(&response))
        .or_else(|| cli_ux::mainline::text(&response))
        .or_else(|| cli_ux::coordination_cli::text(&response))
        .or_else(|| cli_ux::traces::response_text(&response))
        .or_else(|| cli_ux::metrics::text(&response))
        .or_else(|| cli_ux::metrics_cli::text(&response))
        .or_else(|| cli_ux::product_map::response_text(&response))
    {
        let _ = write!(buf, "{text}");
    } else {
        let _ = writeln!(buf, "status: {}", response.status);
        for (key, value) in response.fields {
            let value = cli_ux::work_order::rows(&key, &value).unwrap_or(value);
            let _ = writeln!(buf, "{key}: {value}");
        }
        if let Some(next_step) = response.next_step {
            let _ = writeln!(buf, "next: {next_step}");
        }
    }
    if std::io::stdout().write_all(buf.as_bytes()).is_err() {
        std::process::exit(0);
    }
}

fn print_error(err: &CliError, format: OutputFormat) {
    if matches!(format, OutputFormat::Json) {
        eprintln!("{}", cli_ux::exec::error_json(err));
    } else {
        eprintln!("{err}");
    }
}

fn needs_workspace(command: &Command) -> bool {
    cli_ux::exec::needs_workspace(command)
}

/// `--server <url>`: the command runs on the HTTP API; print its JSON as the
/// CLI would (ADR-040 Decision 9).
fn dispatch_remote(server: &str, project: Option<&str>, command: &Command, format: OutputFormat) {
    let (value, ok) = match cli_ux::serve::client::send(server, project, command) {
        Ok(v) => (v, true),
        Err(v) => (v, false),
    };
    let failed = value.get("status").and_then(|s| s.as_str()) == Some("failed");
    let text = if matches!(format, OutputFormat::Json) {
        value.to_string()
    } else {
        let obj = value.as_object().cloned().unwrap_or_default();
        let mut lines = vec![format!(
            "status: {}",
            obj.get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("error")
        )];
        for (k, v) in &obj {
            if k != "status" && k != "next" {
                lines.push(format!(
                    "{k}: {}",
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string())
                ));
            }
        }
        if let Some(next) = obj.get("next").and_then(|n| n.as_str()) {
            lines.push(format!("next: {next}"));
        }
        lines.join("\n")
    };
    if ok {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    if !ok || failed {
        std::process::exit(1);
    }
}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();

    let raw_format = cli_ux::parse_format_flag(&raw_args);
    let parsed = match parse_cli(raw_args) {
        Ok(p) => p,
        Err(err) => {
            print_error(&err, raw_format);
            std::process::exit(2);
        }
    };
    let format = parsed.globals.format;
    let cli_project = parsed.globals.project.clone();
    let command = parsed.command;

    if let Command::Ui { project } = &command {
        let project = cli_project.as_deref().or(project.as_deref());
        match cli_ux::serve::open_ui(project) {
            Ok(response) => print_response(response, format),
            Err(err) => {
                print_error(&err, format);
                std::process::exit(1);
            }
        }
        return;
    }

    if let Command::Serve { port, open } = command {
        if let Err(err) = cli_ux::serve::run(port, cli_project, open) {
            print_error(&err, format);
            std::process::exit(1);
        }
        return;
    }

    if let Some(server) = parsed.globals.server.as_deref() {
        if !matches!(command, Command::Help | Command::Version) {
            return dispatch_remote(server, cli_project.as_deref(), &command, format);
        }
    }

    if matches!(command, Command::Help) {
        let lang = if let Ok(domain) = WorkspaceDomain::open_with(cli_project.as_deref()) {
            domain.project_language()
        } else {
            cli_ux::project_config::detect_default_language()
        };
        print_response(cli_ux::help_response_for(lang), format);
        return;
    }

    let is_tool_run = matches!(command, Command::ToolRun { .. });

    if matches!(
        command,
        Command::Guide { .. } | Command::Machine(_) | Command::Queue(_) | Command::Cache(_)
    ) {
        match cli_ux::exec::execute(command, cli_project.as_deref()) {
            Ok(response) => {
                let failed = response.status == "failed";
                print_response(response, format);
                if failed {
                    std::process::exit(1);
                }
            }
            Err(err) => {
                print_error(&err, format);
                std::process::exit(1);
            }
        }
        return;
    }

    if let Command::Team(action) = &command {
        match cli_ux::team::execute(action, cli_project.as_deref()) {
            Ok(response) => {
                let failed = response.status == "failed";
                print_response(response, format);
                if failed {
                    std::process::exit(1);
                }
            }
            Err(err) => {
                print_error(&err, format);
                std::process::exit(1);
            }
        }
        return;
    }
    if !needs_workspace(&command) {
        return dispatch_stateless(command, format);
    }

    let domain_result = match &command {
        Command::Init { .. } => WorkspaceDomain::open_or_bootstrap_with(cli_project.as_deref()),
        _ => WorkspaceDomain::open_with(cli_project.as_deref()),
    };
    let mut domain = match domain_result {
        Ok(domain) => domain,
        Err(err) => {
            print_error(&err, format);
            std::process::exit(2);
        }
    };

    dispatch(&mut domain, command, format, is_tool_run);
}

fn dispatch_stateless(command: Command, format: OutputFormat) {
    match run_command_stateless(command) {
        Ok(response) => print_response(response, format),
        Err(err) => {
            print_error(&err, format);
            std::process::exit(1);
        }
    }
}

fn dispatch(
    domain: &mut WorkspaceDomain,
    command: Command,
    format: OutputFormat,
    is_tool_run: bool,
) {
    match run_command(domain, command) {
        Ok(response) => {
            let tool_exit_code = if is_tool_run {
                response
                    .fields
                    .get("exit_code")
                    .and_then(|code| code.parse::<i32>().ok())
            } else {
                None
            };
            let failed = response.status == "failed";
            print_response(response, format);
            if let Some(code) = tool_exit_code {
                std::process::exit(code);
            }
            if failed {
                std::process::exit(1);
            }
        }
        Err(err) => {
            print_error(&err, format);
            std::process::exit(1);
        }
    }
}
