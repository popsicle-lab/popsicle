//! `machine.intent` on the machine registry (`storage::machines`, `::resources`).

use storage::machines::{Acceptance, Host, Machine as Record, Registry, CONTACT_TTL_SECS};
use storage::resources::{Needs, Request};

use crate::{Dir, Outcome, Rejected, SetUp};

const NOW: i64 = 2_000_000;
const ID: &str = "M1";
const PROJECT: &str = "W1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Accepting,
    Paused,
    Retired,
}

#[derive(Debug, Clone)]
pub struct Machine {
    pub records: i64,
    pub name: i64,
    pub acceptance: State,
    pub linked_projects: i64,
    pub running_tasks: i64,
    pub online: bool,
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub linked: bool,
    pub granted: bool,
}

#[derive(Debug, Clone)]
pub struct Budget {
    pub slots: i64,
    pub used: i64,
    pub exclusive_free: bool,
    pub compatible: bool,
    pub reservations: i64,
}

pub(crate) fn host() -> Host {
    Host {
        key: "host".into(),
        label: "host".into(),
        os: "linux".into(),
        arch: "x86_64".into(),
        cpus: Some(4),
        memory_total: None,
        memory_available: None,
        disk_total: None,
        disk_available: None,
    }
}

struct World {
    _home: Dir,
    registry: Registry,
}

impl World {
    /// A registry with what `m` says; the machine is recorded `m.records`
    /// times, as far as the registry lets one host be recorded.
    fn new(m: &Machine) -> Self {
        let home = Dir::new("machine");
        let mut registry = Registry::open(&home.0).expect("registry");
        for i in 0..m.records.clamp(0, 3) {
            let id = if i == 0 {
                ID.into()
            } else {
                format!("M{}", i + 1)
            };
            let name = name_of(m.name);
            let _ = registry.register(&host(), Some(&name), &id, NOW);
        }
        let set = |to| registry.set_acceptance(ID, to, None, NOW);
        let _ = match m.acceptance {
            State::Accepting => Ok(()),
            State::Paused => set(Acceptance::Paused),
            State::Retired => set(Acceptance::Retired),
        };
        for i in 0..m.linked_projects.clamp(0, 3) {
            let _ = registry.link(ID, &format!("other-{i}"), "other", NOW);
        }
        Self {
            _home: home,
            registry,
        }
    }

    fn record(&self) -> Option<Record> {
        let all = self.registry.list().expect("list");
        all.into_iter().find(|r| r.id == ID)
    }

    /// Write back what the registry has now.
    fn read(&self, m: &mut Machine) {
        m.records = self.registry.list().expect("list").len() as i64;
        let Some(r) = self.record() else { return };
        m.name = r.name.trim_start_matches('n').parse().expect("our name");
        m.acceptance = match r.acceptance {
            Acceptance::Accepting => State::Accepting,
            Acceptance::Paused => State::Paused,
            Acceptance::Retired => State::Retired,
        };
        if m.linked_projects <= 3 {
            m.linked_projects = r.projects.len() as i64;
        }
    }
}

fn name_of(n: i64) -> String {
    format!("n{n}")
}

/// When the machine is asked: soon after, or long after it was heard from.
fn asked_at(m: &Machine) -> i64 {
    if m.online {
        NOW
    } else {
        NOW + CONTACT_TTL_SECS + 1
    }
}

pub fn register(m: &mut Machine) -> Outcome {
    let mut w = World::new(m);
    // The registry holds one record per host; it did not take the others.
    if w.registry.list()?.len() as i64 != m.records {
        return Err(Rejected);
    }
    w.registry
        .register(&host(), Some(&name_of(m.name)), "again", NOW)?;
    let found = w.registry.list()?.len() as i64;
    if m.records == 1 {
        w.read(m);
    }
    m.records = found;
    Ok(())
}

pub fn rename(m: &mut Machine, new_name: i64) -> Outcome {
    let w = World::new(m);
    let recorded = w.record().filter(|_| m.records == 1).ok_or(Rejected)?;
    w.registry.rename(&recorded.id, &name_of(new_name))?;
    w.read(m);
    Ok(())
}

fn set_state(m: &mut Machine, to: Acceptance) -> Outcome {
    let w = World::new(m);
    let id = if m.records == 1 { ID } else { "unknown" };
    w.registry.set_acceptance(id, to, None, NOW)?;
    w.read(m);
    Ok(())
}

pub fn pause(m: &mut Machine) -> Outcome {
    set_state(m, Acceptance::Paused)
}

pub fn resume(m: &mut Machine) -> Outcome {
    set_state(m, Acceptance::Accepting)
}

pub fn retire(m: &mut Machine) -> Outcome {
    set_state(m, Acceptance::Retired)
}

pub fn offer(m: &mut Machine, o: &mut Offer) -> Outcome {
    let w = World::new(m);
    if o.linked {
        let _ = w.registry.link(ID, PROJECT, "p", NOW);
    }
    let record = w.record().filter(|_| m.records == 1).ok_or(Rejected)?;
    if !storage::machines::refusals(&record, Some(PROJECT), asked_at(m)).is_empty() {
        return Err(Rejected);
    }
    o.granted = true;
    Ok(())
}

fn needs(slots: u32) -> Needs {
    Needs {
        slots,
        ..Default::default()
    }
}

/// Slots in use, and by how many reservations.
fn usage(w: &World) -> (i64, i64) {
    w.record().map_or((0, 0), |r| {
        (i64::from(r.used_slots()), r.reservations.len() as i64)
    })
}

/// Reserve `slots` as set-up, whatever the machine is configured to have.
fn occupy(w: &mut World, id: &str, needs: &Needs) {
    w.registry
        .configure(ID, Some(u32::MAX), None, None)
        .expect("configure");
    w.registry.link(ID, "holder", "holder", NOW).expect("link");
    let request = Request {
        id,
        workspace_id: "holder",
        holder: "holder",
        needs,
    };
    w.registry
        .reserve(&request, NOW)
        .expect("reserve")
        .expect("set-up reservation");
}

pub fn reserve(m: &Machine, o: &Offer, b: &mut Budget, cost: i64) -> Outcome {
    let (mut slots, used) = (u32::try_from(b.slots.max(0))?, u32::try_from(b.used)?);
    let mut healthy = m.clone();
    healthy.acceptance = State::Accepting;
    healthy.linked_projects = 0;
    let mut w = World::new(&healthy);
    if m.records == 1 {
        let mut held = needs(used.max(1));
        if !b.exclusive_free {
            held.exclusive.push("target".into());
        }
        if used > 0 || !b.exclusive_free {
            // Who holds only the exclusive thing takes a slot for it; the
            // machine has one more, so that the free ones stay the same.
            slots += held.slots - used;
            occupy(&mut w, "held", &held);
        }
        w.registry.configure(ID, Some(slots), None, None)?;
        if o.linked {
            w.registry.link(ID, PROJECT, "p", NOW).set_up();
        }
        match m.acceptance {
            State::Accepting => {}
            State::Paused => w
                .registry
                .set_acceptance(ID, Acceptance::Paused, None, NOW)
                .set_up(),
            State::Retired => w
                .registry
                .set_acceptance(ID, Acceptance::Retired, None, NOW)
                .set_up(),
        }
    }
    let mut wanted = needs(u32::try_from(cost)?);
    wanted.exclusive.push("target".into());
    if !b.compatible {
        wanted.tools.push("not-installed".into());
    }
    let before = usage(&w);
    let request = Request {
        id: "asked",
        workspace_id: PROJECT,
        holder: "p",
        needs: &wanted,
    };
    w.registry
        .reserve(&request, asked_at(m))?
        .map_err(|_| Rejected)?;
    let after = usage(&w);
    b.used += after.0 - before.0;
    b.reservations += after.1 - before.1;
    Ok(())
}

pub fn release(b: &mut Budget, cost: i64, held: bool) -> Outcome {
    let m = Machine {
        records: 1,
        name: 1,
        acceptance: State::Accepting,
        linked_projects: 0,
        running_tasks: 0,
        online: true,
    };
    let mut w = World::new(&m);
    // A reservation is part of what is used; one that is larger, or that
    // nobody holds, is not in the registry.
    let exists = held && b.reservations > 0 && cost > 0 && cost <= b.used;
    if exists {
        occupy(&mut w, "mine", &needs(u32::try_from(cost)?));
    }
    let rest = b.used - if exists { cost } else { 0 };
    if rest > 0 {
        occupy(&mut w, "others", &needs(u32::try_from(rest)?));
    }
    let before = usage(&w);
    if !w.registry.release("mine")? {
        return Err(Rejected);
    }
    let after = usage(&w);
    b.used += after.0 - before.0;
    b.reservations += after.1 - before.1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    /// The solver's cases have a task larger than the whole machine; these
    /// would fit if nothing else were running.
    #[test]
    fn slots_in_use_are_not_handed_out_again() {
        let m = Machine {
            records: 1,
            name: 1,
            acceptance: State::Accepting,
            linked_projects: 0,
            running_tasks: 0,
            online: true,
        };
        let o = Offer {
            linked: true,
            granted: false,
        };
        for (slots, used, cost, fits) in [
            (4, 3, 1, true),
            (4, 3, 2, false),
            (4, 1, 4, false),
            (1, 1, 1, false),
        ] {
            let mut b = Budget {
                slots,
                used,
                exclusive_free: true,
                compatible: true,
                reservations: 1,
            };
            let given = reserve(&m, &o, &mut b, cost).is_ok();
            claim_eq!(given, fits, "{cost} of {slots} with {used} in use");
            claim!(b.used <= slots);
        }
    }
}
