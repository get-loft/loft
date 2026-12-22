//! The Loft CI queue (ADR 0012): which CI runs start, given the Loft's CI slots, the CI runs running and those that
//! wait, in one pass in the order they were asked for. A pure function: [`crate::loft_ci`] keeps the runs and calls it
//! whenever one is asked for or ends, and when the CI slots or a project's CI locks change.
//!
//! A CI run starts when a CI slot is free, no CI run of its project runs or waits before it, and no CI run running
//! lists one of its CI locks: a project runs one CI run at a time, since its runs share one checkout (a Lead's tried
//! recipe counts as one of its project's runs), and two projects that list the same CI lock never run together. One
//! that waits for its project or a CI lock takes no CI slot, so it never holds back a run of another project asked for
//! after it that doesn't list that name. A run that waits keeps its CI locks for itself: one asked for after it that
//! lists one of them waits behind it, instead of starting first and making it wait longer.

use std::collections::HashSet;

/// A CI run running or waiting, as the queue sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// Its project's name: runs of one project never run together.
    pub project: String,
    /// Its project's CI locks: those it started with while it runs, its project's now while it waits.
    pub locks: Vec<String>,
}

/// Why a CI run waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Every CI slot holds a CI run.
    Slot,
    /// A CI run of its own project runs, or waits before it.
    Project,
    /// This CI lock, one of its project's: a CI run of another project that lists it runs, or waits before it.
    Lock(String),
}

impl Wait {
    /// The reason as the API names it: `slot`, `project` or `lock`.
    pub fn kind(&self) -> &'static str {
        match self {
            Wait::Slot => "slot",
            Wait::Project => "project",
            Wait::Lock(_) => "lock",
        }
    }

    /// The CI lock it waits for, when it waits for one.
    pub fn lock(&self) -> Option<&str> {
        match self {
            Wait::Lock(name) => Some(name),
            _ => None,
        }
    }
}

/// What [`schedule`] decides: the runs that start now, in the order they were asked for, and why each of the others
/// waits, in that order too.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub start: Vec<String>,
    pub waits: Vec<(String, Wait)>,
}

/// Which of `waiting` (in the order they were asked for) start, with `slots` CI slots and `running` the CI runs
/// already running, and why each of the others waits. With fewer slots than runs running (the user lowered the number)
/// none starts: those running end first. There is always at least one slot, so Loft CI never stalls on a 0.
pub fn schedule(slots: usize, running: &[Entry], waiting: &[Entry]) -> Plan {
    let mut free = slots.max(1).saturating_sub(running.len());
    // The projects with a run running or starting, and those with one waiting before the run looked at.
    let mut busy: HashSet<&str> = running.iter().map(|e| e.project.as_str()).collect();
    let mut before: HashSet<&str> = HashSet::new();
    // The CI locks a run running or starting holds, and those a run waiting before the run looked at keeps.
    let mut held: HashSet<&str> = running.iter().flat_map(|e| e.locks.iter().map(String::as_str)).collect();
    let mut kept: HashSet<&str> = HashSet::new();
    let mut plan = Plan::default();
    for e in waiting {
        let project = e.project.as_str();
        // A lock held by a run running names what it really waits for, ahead of one a waiting run keeps.
        let lock = e.locks.iter().find(|l| held.contains(l.as_str())).or_else(|| e.locks.iter().find(|l| kept.contains(l.as_str())));
        if busy.contains(project) || before.contains(project) {
            plan.waits.push((e.id.clone(), Wait::Project));
        } else if let Some(lock) = lock {
            plan.waits.push((e.id.clone(), Wait::Lock(lock.clone())));
        } else if free > 0 {
            free -= 1;
            busy.insert(project);
            held.extend(e.locks.iter().map(String::as_str));
            plan.start.push(e.id.clone());
            continue;
        } else {
            plan.waits.push((e.id.clone(), Wait::Slot));
        }
        before.insert(project);
        kept.extend(e.locks.iter().map(String::as_str));
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries `"<project><n>"`: the project is the id without its digits (`a1` and `a2` are both of `a`).
    fn entries(ids: &[&str]) -> Vec<Entry> {
        ids.iter().map(|id| Entry { id: id.to_string(), project: id.trim_end_matches(|c: char| c.is_ascii_digit()).to_string(), locks: vec![] }).collect()
    }

    /// Entries like [`entries`], each `"<id>:<lock>,<lock>"` listing its CI locks (`"a1:pg"`, or `"b1"` with none).
    fn locked(ids: &[&str]) -> Vec<Entry> {
        ids.iter()
            .map(|s| {
                let (id, locks) = s.split_once(':').unwrap_or((s, ""));
                let locks = locks.split(',').filter(|l| !l.is_empty()).map(str::to_string).collect();
                Entry { locks, ..entries(&[id]).remove(0) }
            })
            .collect()
    }

    fn plan_locked(slots: usize, running: &[&str], waiting: &[&str]) -> (Vec<String>, Vec<(String, Wait)>) {
        let p = schedule(slots, &locked(running), &locked(waiting));
        (p.start, p.waits)
    }

    fn lock(name: &str) -> Wait {
        Wait::Lock(name.to_string())
    }

    fn plan(slots: usize, running: &[&str], waiting: &[&str]) -> (Vec<String>, Vec<(String, Wait)>) {
        let p = schedule(slots, &entries(running), &entries(waiting));
        (p.start, p.waits)
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    fn waits(w: &[(&str, Wait)]) -> Vec<(String, Wait)> {
        w.iter().map(|(id, why)| (id.to_string(), why.clone())).collect()
    }

    #[test]
    fn with_one_ci_slot_one_run_runs_at_a_time_oldest_first() {
        assert_eq!(plan(1, &[], &["a1", "b1", "c1"]), (ids(&["a1"]), waits(&[("b1", Wait::Slot), ("c1", Wait::Slot)])));
        assert_eq!(plan(1, &["a1"], &["b1", "c1"]), (ids(&[]), waits(&[("b1", Wait::Slot), ("c1", Wait::Slot)])));
        assert_eq!(plan(1, &[], &[]), (ids(&[]), waits(&[])));
    }

    #[test]
    fn with_two_ci_slots_two_projects_start_together_and_a_third_waits_for_a_slot() {
        assert_eq!(plan(2, &[], &["a1", "b1", "c1"]), (ids(&["a1", "b1"]), waits(&[("c1", Wait::Slot)])));
        assert_eq!(plan(2, &["a1"], &["b1", "c1"]), (ids(&["b1"]), waits(&[("c1", Wait::Slot)])));
        // One slot frees: the oldest waiting starts.
        assert_eq!(plan(2, &["b1"], &["c1", "d1"]), (ids(&["c1"]), waits(&[("d1", Wait::Slot)])));
    }

    #[test]
    fn two_runs_of_one_project_never_run_together_whatever_the_free_slots() {
        assert_eq!(plan(4, &["a1"], &["a2"]), (ids(&[]), waits(&[("a2", Wait::Project)])));
        assert_eq!(plan(4, &[], &["a1", "a2", "a3"]), (ids(&["a1"]), waits(&[("a2", Wait::Project), ("a3", Wait::Project)])));
        // Waiting for a slot before it, a run of its project still comes first.
        assert_eq!(plan(1, &["b1"], &["a1", "a2"]), (ids(&[]), waits(&[("a1", Wait::Slot), ("a2", Wait::Project)])));
    }

    #[test]
    fn a_run_waiting_for_its_project_never_holds_back_another_projects_run_asked_for_after_it() {
        assert_eq!(plan(2, &["a1"], &["a2", "b1"]), (ids(&["b1"]), waits(&[("a2", Wait::Project)])));
        // It takes no slot either: the slot left goes to the next project.
        assert_eq!(plan(3, &["a1"], &["a2", "a3", "b1", "c1", "d1"]), (ids(&["b1", "c1"]), waits(&[("a2", Wait::Project), ("a3", Wait::Project), ("d1", Wait::Slot)])));
    }

    #[test]
    fn more_ci_slots_start_more_runs_and_fewer_stop_none_of_those_running() {
        let running = ["a1", "b1"];
        assert_eq!(plan(2, &running, &["c1", "d1"]).0, ids(&[]));
        assert_eq!(plan(3, &running, &["c1", "d1"]).0, ids(&["c1"]));
        assert_eq!(plan(4, &running, &["c1", "d1"]).0, ids(&["c1", "d1"]));
        // Fewer slots than runs running: none starts until enough of them ended; none is stopped.
        assert_eq!(plan(1, &running, &["c1"]), (ids(&[]), waits(&[("c1", Wait::Slot)])));
        assert_eq!(plan(1, &["a1"], &["c1"]), (ids(&[]), waits(&[("c1", Wait::Slot)])));
        assert_eq!(plan(1, &[], &["c1"]), (ids(&["c1"]), waits(&[])));
        // No slot at all (never saved, and brought back to 1 when read): still one slot, never a stall.
        assert_eq!(plan(0, &[], &["c1", "d1"]), (ids(&["c1"]), waits(&[("d1", Wait::Slot)])));
        assert_eq!(plan(0, &["a1"], &["c1"]), (ids(&[]), waits(&[("c1", Wait::Slot)])));
    }

    #[test]
    fn with_two_ci_slots_runs_of_two_projects_that_share_a_ci_lock_run_one_after_the_other() {
        // Both list pg: b1 waits for it, though a slot is free.
        assert_eq!(plan_locked(2, &[], &["a1:pg", "b1:pg"]), (ids(&["a1"]), waits(&[("b1", lock("pg"))])));
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1:pg"]), (ids(&[]), waits(&[("b1", lock("pg"))])));
        // a1 ended: b1 starts.
        assert_eq!(plan_locked(2, &[], &["b1:pg"]), (ids(&["b1"]), waits(&[])));
        // No name in common: they run together.
        assert_eq!(plan_locked(2, &[], &["a1:pg", "b1:redis"]), (ids(&["a1", "b1"]), waits(&[])));
        assert_eq!(plan_locked(2, &["a1:pg,port:80"], &["b1:redis"]), (ids(&["b1"]), waits(&[])));
        // One name in common out of several is enough, and the one held is the one named.
        assert_eq!(plan_locked(3, &["a1:pg,port:80"], &["b1:redis,port:80"]), (ids(&[]), waits(&[("b1", lock("port:80"))])));
    }

    #[test]
    fn a_run_waiting_for_a_ci_lock_takes_no_slot_and_never_holds_back_a_later_run_without_that_name() {
        // b1 waits for pg; c1, asked for after it, lists nothing in common and takes the free slot.
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1:pg", "c1"]), (ids(&["c1"]), waits(&[("b1", lock("pg"))])));
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1:pg", "c1:redis"]), (ids(&["c1"]), waits(&[("b1", lock("pg"))])));
        // With three slots, two later runs still start: the one waiting for its lock holds none.
        assert_eq!(plan_locked(3, &["a1:pg"], &["b1:pg", "c1", "d1"]), (ids(&["c1", "d1"]), waits(&[("b1", lock("pg"))])));
        // A run that waits for a slot names the slot, not a lock nothing holds.
        assert_eq!(plan_locked(1, &["a1:pg"], &["b1:redis"]), (ids(&[]), waits(&[("b1", Wait::Slot)])));
    }

    #[test]
    fn a_waiting_run_keeps_its_ci_locks_so_a_later_run_listing_one_of_them_never_starts_first() {
        // b1 waits for pg (a1 holds it) and also lists redis; c1, asked for after, lists redis: it waits for b1.
        assert_eq!(plan_locked(3, &["a1:pg"], &["b1:pg,redis", "c1:redis"]), (ids(&[]), waits(&[("b1", lock("pg")), ("c1", lock("redis"))])));
        // a1 ended: b1 starts, and c1 still waits, now for the run that holds redis.
        assert_eq!(plan_locked(3, &[], &["b1:pg,redis", "c1:redis"]), (ids(&["b1"]), waits(&[("c1", lock("redis"))])));
        // A run waiting for a slot keeps its locks too.
        assert_eq!(plan_locked(1, &["a1"], &["b1:pg", "c1:pg"]), (ids(&[]), waits(&[("b1", Wait::Slot), ("c1", lock("pg"))])));
        // A run waiting for its project keeps its locks as well.
        assert_eq!(plan_locked(2, &["a1"], &["a2:pg", "b1:pg"]), (ids(&[]), waits(&[("a2", Wait::Project), ("b1", lock("pg"))])));
    }

    #[test]
    fn a_running_run_holds_the_ci_locks_it_started_with_and_the_waiting_ones_have_their_projects_now() {
        // a1 started with pg and its project dropped it since: a1 still holds pg until it ends.
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1:pg"]), (ids(&[]), waits(&[("b1", lock("pg"))])));
        // b's project dropped pg while b1 waited: the queue reads b1's locks as they are now, and it starts.
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1"]), (ids(&["b1"]), waits(&[])));
        // b's project added pg while b1 waited: it waits for it now.
        assert_eq!(plan_locked(2, &["a1:pg"], &["b1:redis,pg"]), (ids(&[]), waits(&[("b1", lock("pg"))])));
    }
}
