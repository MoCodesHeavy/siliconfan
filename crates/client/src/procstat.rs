//! CPU time used by a process and all its descendants (the app's WebKit renderers).
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// `(ppid, utime + stime)` from one `/proc/<pid>/stat` line. The command name may contain
/// spaces and parentheses, so fields are counted from the last `)`.
fn parse_stat(s: &str) -> Option<(u32, u64)> {
    let rest = &s[s.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    // After ")": state(3) ppid(4) … utime(14) stime(15) → indices 0, 1, 11, 12.
    Some((f.get(1)?.parse().ok()?, f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?))
}

/// utime + stime (clock ticks) of `root_pid` and every descendant, from `/proc/<pid>/stat`.
/// 0 when `root_pid` doesn't exist.
pub fn tree_cpu_jiffies(proc_: &Path, root_pid: u32) -> u64 {
    let Ok(entries) = fs::read_dir(proc_) else { return 0 };
    let procs: HashMap<u32, (u32, u64)> = entries
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| Some((pid, parse_stat(&fs::read_to_string(proc_.join(pid.to_string()).join("stat")).ok()?)?)))
        .collect();
    if !procs.contains_key(&root_pid) {
        return 0;
    }
    let mut total = 0;
    let mut todo = vec![root_pid];
    let mut seen = std::collections::HashSet::new();
    while let Some(p) = todo.pop() {
        if !seen.insert(p) {
            continue; // a malformed /proc entry must not loop forever
        }
        total += procs.get(&p).map_or(0, |(_, j)| *j);
        todo.extend(procs.iter().filter(|(_, (pp, _))| *pp == p).map(|(c, _)| *c));
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn stat(root: &Path, pid: u32, ppid: u32, utime: u64, stime: u64) {
        fs::create_dir_all(root.join(pid.to_string())).unwrap();
        // pid (comm with space) state ppid … field 14 utime, 15 stime
        let mut f: Vec<String> = vec![pid.to_string(), "(Web Content)".into(), "S".into(), ppid.to_string()];
        f.extend((5..=13).map(|_| "0".to_string()));
        f.push(utime.to_string());
        f.push(stime.to_string());
        f.extend((16..=20).map(|_| "0".to_string()));
        fs::write(root.join(pid.to_string()).join("stat"), f.join(" ") + "\n").unwrap();
    }

    #[test]
    fn sums_descendants() {
        let t = tempfile::tempdir().unwrap();
        stat(t.path(), 10, 1, 5, 1);
        stat(t.path(), 11, 10, 7, 2);
        stat(t.path(), 12, 11, 3, 3);
        stat(t.path(), 20, 1, 100, 100);
        stat(t.path(), 30, 30, 1, 1); // its own parent
        fs::create_dir_all(t.path().join("self")).unwrap();
        assert_eq!(tree_cpu_jiffies(t.path(), 10), 5 + 1 + 7 + 2 + 3 + 3);
        assert_eq!(tree_cpu_jiffies(t.path(), 99), 0);
        assert_eq!(tree_cpu_jiffies(t.path(), 30), 2);
    }
}
