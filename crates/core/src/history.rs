use std::collections::{HashMap, VecDeque};

use crate::metric::Sample;

/// Per-metric ring buffer of `(unix_seconds, value)` points.
#[derive(Debug, Clone)]
pub struct History {
    capacity: usize,
    series: HashMap<String, VecDeque<(u64, f64)>>,
}

impl History {
    pub fn new(capacity: usize) -> History {
        History { capacity: capacity.max(1), series: HashMap::new() }
    }

    pub fn push(&mut self, t: u64, samples: &[Sample]) {
        for s in samples {
            let q = self.series.entry(s.id.clone()).or_default();
            if q.len() == self.capacity {
                q.pop_front();
            }
            q.push_back((t, s.value));
        }
    }

    /// Points for `id` with `t >= since`, oldest first.
    pub fn series(&self, id: &str, since: u64) -> Vec<(u64, f64)> {
        self.series
            .get(id)
            .map(|q| q.iter().filter(|(t, _)| *t >= since).copied().collect())
            .unwrap_or_default()
    }

    pub fn latest(&self) -> HashMap<String, f64> {
        self.series
            .iter()
            .filter_map(|(id, q)| q.back().map(|(_, v)| (id.clone(), *v)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, v: f64) -> Sample {
        Sample { id: id.into(), value: v }
    }

    #[test]
    fn history_drops_oldest_beyond_capacity() {
        let mut h = History::new(3);
        for t in 0..5 {
            h.push(t, &[s("a", t as f64)]);
        }
        assert_eq!(h.series("a", 0), vec![(2, 2.0), (3, 3.0), (4, 4.0)]);
    }

    #[test]
    fn series_respects_since_and_unknown_id() {
        let mut h = History::new(10);
        for t in 0..5 {
            h.push(t, &[s("a", 1.0)]);
        }
        assert_eq!(h.series("a", 3).len(), 2);
        assert!(h.series("nope", 0).is_empty());
    }

    #[test]
    fn latest_returns_last_value_per_metric() {
        let mut h = History::new(10);
        h.push(0, &[s("a", 1.0)]);
        h.push(1, &[s("a", 2.0), s("b", 5.0)]);
        let l = h.latest();
        assert_eq!(l.get("a"), Some(&2.0));
        assert_eq!(l.get("b"), Some(&5.0));
        assert_eq!(l.len(), 2);
    }
}
