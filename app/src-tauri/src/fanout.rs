//! Which shown windows still need the metric list (`info`, ~26 KB of the ~41 KB a second).
//! Each window gets it once, again when it changes, and again after being hidden; otherwise
//! `info: null` (the UI keeps the last one).
use std::collections::HashSet;

use siliconfan_core::metric::MetricInfo;

#[derive(Default)]
pub struct InfoSent {
    last: Vec<MetricInfo>,
    has: HashSet<String>,
}

/// What a window gets this tick.
#[derive(Debug, PartialEq)]
pub enum Send {
    Nothing,
    WithInfo,
    WithoutInfo,
}

impl InfoSent {
    /// Call once per tick with the tick's `info`, then `window` for each window.
    pub fn tick(&mut self, info: &[MetricInfo]) {
        if self.last != info {
            self.last = info.to_vec();
            self.has.clear();
        }
    }

    /// Forgets windows that no longer exist: one built again later gets the list again.
    pub fn keep<'a>(&mut self, labels: impl IntoIterator<Item = &'a String>) {
        let alive: HashSet<&String> = labels.into_iter().collect();
        self.has.retain(|l| alive.contains(l));
    }

    pub fn window(&mut self, label: &str, visible: bool) -> Send {
        if !visible {
            self.has.remove(label);
            Send::Nothing
        } else if self.has.insert(label.to_string()) {
            Send::WithInfo
        } else {
            Send::WithoutInfo
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::metric::{Group, Unit};

    fn m(label: &str) -> Vec<MetricInfo> {
        vec![MetricInfo::new("a", label, Group::Power, Unit::Watt)]
    }

    #[test]
    fn info_once_then_on_change_and_after_hiding() {
        let mut s = InfoSent::default();
        s.tick(&m("A"));
        assert_eq!(s.window("main", true), Send::WithInfo);
        assert_eq!(s.window("mini", false), Send::Nothing);
        s.tick(&m("A"));
        assert_eq!(s.window("main", true), Send::WithoutInfo);
        assert_eq!(s.window("mini", true), Send::WithInfo); // shown now
        s.tick(&m("B")); // relabelled: everyone again
        assert_eq!(s.window("main", true), Send::WithInfo);
        assert_eq!(s.window("main", true), Send::WithoutInfo);
        s.window("main", false);
        assert_eq!(s.window("main", true), Send::WithInfo); // after hiding
    }

    #[test]
    fn a_window_built_again_gets_info_again() {
        let mut s = InfoSent::default();
        s.tick(&m("A"));
        assert_eq!(s.window("main", true), Send::WithInfo);
        assert_eq!(s.window("mini", true), Send::WithInfo);
        s.keep(&["mini".to_string()]); // main was destroyed while hidden
        s.tick(&m("A"));
        assert_eq!(s.window("mini", true), Send::WithoutInfo);
        assert_eq!(s.window("main", true), Send::WithInfo); // built again
    }
}
