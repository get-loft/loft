//! The Loft CI queue (ADR 0012): which CI runs start, given the Loft's CI slots, the CI runs running and those that
//! wait, in one pass in the order they were asked for. A pure function: [`crate::loft_ci`] keeps the runs and calls it
//! whenever one is asked for or ends, and when the CI slots change.
//!
//! A CI run starts when a CI slot is free and no CI run of its project runs or waits before it: a project runs one CI
//! run at a time, since its runs share one checkout (a Lead's tried recipe counts as one of its project's runs). One
//! that waits for its project takes no CI slot, so it never holds back a run of another project asked for after it.

use std::collections::HashSet;

use serde::Serialize;

/// A CI run running or waiting, as the queue sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// Its project's name: runs of one project never run together.
    pub project: String,
}

/// Why a CI run waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    /// Every CI slot holds a CI run.
    Slot,
    /// A CI run of its own project runs, or waits before it.
    Project,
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
    let mut plan = Plan::default();
    for e in waiting {
        let project = e.project.as_str();
        if busy.contains(project) || before.contains(project) {
            plan.waits.push((e.id.clone(), Wait::Project));
        } else if free > 0 {
            free -= 1;
            busy.insert(project);
            plan.start.push(e.id.clone());
        } else {
            plan.waits.push((e.id.clone(), Wait::Slot));
        }
        before.insert(project);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries `"<project><n>"`: the project is the id without its digits (`a1` and `a2` are both of `a`).
    fn entries(ids: &[&str]) -> Vec<Entry> {
        ids.iter().map(|id| Entry { id: id.to_string(), project: id.trim_end_matches(|c: char| c.is_ascii_digit()).to_string() }).collect()
    }

    fn plan(slots: usize, running: &[&str], waiting: &[&str]) -> (Vec<String>, Vec<(String, Wait)>) {
        let p = schedule(slots, &entries(running), &entries(waiting));
        (p.start, p.waits)
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    fn waits(w: &[(&str, Wait)]) -> Vec<(String, Wait)> {
        w.iter().map(|(id, why)| (id.to_string(), *why)).collect()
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
}
