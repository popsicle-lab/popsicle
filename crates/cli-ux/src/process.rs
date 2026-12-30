//! Processes popsicle starts and has to find again after a restart (PDR-020).
//! A process is known by its pid together with the time it started, so a pid
//! the system gave to someone else is not mistaken for ours.

use std::process::Command;
use std::time::{Duration, Instant};

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// When the process `pid` started, in a form that is only compared; `None`
/// when there is no such process or it has ended and waits to be collected.
pub fn started_at(pid: u32) -> Option<String> {
    if cfg!(target_os = "linux") {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The command name, in parentheses, may contain anything.
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        if fields.first() == Some(&"Z") {
            return None;
        }
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        return Some(format!("{} {}", boot.trim(), fields.get(19)?));
    }
    let line = output("ps", &["-o", "stat=,lstart=", "-p", &pid.to_string()])?;
    let (state, started) = line.split_once(char::is_whitespace)?;
    (!state.starts_with('Z')).then(|| started.trim().to_string())
}

/// Whether any process of the group is still there.
pub fn group_is_alive(group: u32) -> bool {
    let group = group.to_string();
    output("ps", &["-A", "-o", "pgid=,stat="])
        .unwrap_or_default()
        .lines()
        .any(|line| {
            let mut fields = line.split_whitespace();
            fields.next() == Some(&group) && fields.next().is_some_and(|s| !s.starts_with('Z'))
        })
}

/// End every process of the group: ask first, then insist. `false` when some
/// are still there afterwards.
pub fn end_group(group: u32) -> bool {
    for (signal, patience) in [("TERM", 5), ("KILL", 5)] {
        if !group_is_alive(group) {
            return true;
        }
        let _ = Command::new("sh")
            .args(["-c", &format!("kill -s {signal} -- -{group}")])
            .stderr(std::process::Stdio::null())
            .status();
        let deadline = Instant::now() + Duration::from_secs(patience);
        while Instant::now() < deadline {
            if !group_is_alive(group) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    !group_is_alive(group)
}

/// Start `popsicle <args>` on its own: it outlives this process and the
/// terminal, and leads a process group of its own.
#[cfg(unix)]
pub fn start_detached(args: &[&str]) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    Command::new(std::env::current_exe()?)
        .args(args)
        .current_dir("/")
        .env_remove("POPSICLE_SESSION")
        .env_remove("POPSICLE_PROJECT")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

#[cfg(not(unix))]
pub fn start_detached(_args: &[&str]) -> std::io::Result<std::process::Child> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "background checks need macOS or Linux",
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    #[test]
    fn a_process_is_recognized_and_its_group_can_be_ended() {
        let mut child = Command::new("sh")
            .args(["-c", "sleep 60 & sleep 60"])
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        let started = started_at(pid).unwrap();
        assert_eq!(started_at(pid), Some(started));
        assert!(group_is_alive(pid));
        // Collects the leader, so that only its child may be left.
        let waiter = std::thread::spawn(move || child.wait());
        assert!(end_group(pid));
        waiter.join().unwrap().unwrap();
        assert_eq!(started_at(pid), None);
        assert!(!group_is_alive(pid));
    }
}
