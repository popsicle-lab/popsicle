//! Why something waits: a sentence for the terminal, and a code with its
//! arguments, which the web UI puts in the language of the reader (PDR-029).

use serde::Serialize;
use serde_json::{json, Value};
use storage::queue::Wait;
use storage::resources::Denial;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reason {
    pub code: &'static str,
    pub args: Value,
    #[serde(skip)]
    pub text: String,
}

impl Reason {
    pub fn new(code: &'static str, args: Value, text: impl Into<String>) -> Self {
        Self {
            code,
            args,
            text: text.into(),
        }
    }
}

/// The numbers and names in a refusal of a machine.
fn denial_args(d: &Denial) -> Value {
    match d {
        Denial::WrongOs { needs } | Denial::WrongArch { needs } => json!({ "needs": needs }),
        Denial::MissingRole(role) => json!({ "role": role }),
        Denial::MissingTools(tools) => json!({ "tools": tools }),
        Denial::NotInPool(pool) => json!({ "pool": pool }),
        Denial::TooLarge { needs, slots } => json!({ "needs": needs, "slots": slots }),
        Denial::SlotsFull { needs, free } => json!({ "needs": needs, "free": free }),
        Denial::ExclusiveInUse { name, holder } => json!({ "name": name, "holder": holder }),
        Denial::LowDisk { needs_gb, free_gb } => json!({ "needs": needs_gb, "free": free_gb }),
        Denial::Refused(_) | Denial::NoExecutor => json!({}),
    }
}

/// Why a queued job does not start, one by one.
pub fn of_wait(wait: &Wait) -> Vec<Reason> {
    let text = wait.message();
    match wait {
        Wait::NoMachine => vec![Reason::new("no_machine", json!({}), text)],
        Wait::Machine(machine, why) => why
            .iter()
            .map(|d| {
                let mut args = denial_args(d);
                args["machine"] = json!(machine);
                Reason::new(d.code(), args, d.message())
            })
            .collect(),
        Wait::KeptFor { machine, job } => {
            let args = json!({ "machine": machine, "job": job });
            vec![Reason::new("kept_for", args, text)]
        }
        Wait::SameCheck { job } => vec![Reason::new("same_check", json!({ "job": job }), text)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_says_which_machine_and_how_much() {
        let why = vec![
            Denial::SlotsFull { needs: 2, free: 1 },
            Denial::MissingRole("gpu".into()),
        ];
        let all = of_wait(&Wait::Machine("m1".into(), why));
        assert_eq!(
            json!(all),
            json!([
                {"code": "slots_full", "args": {"needs": 2, "free": 1, "machine": "m1"}},
                {"code": "missing_role", "args": {"role": "gpu", "machine": "m1"}},
            ])
        );
    }
}
