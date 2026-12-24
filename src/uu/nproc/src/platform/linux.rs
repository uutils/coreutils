// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore NPROCESSORS SCHED ONLN getaffinity getscheduler sched sysconf

use std::fs::read_to_string;
use std::path::Path;

pub(crate) fn available_parallelism() -> usize {
    // return all online cores if sched_getaffinity syscall failed as same as GNU
    let affinity = rustix::thread::sched_getaffinity(None).map_or_else(
        // SAFETY: _SC_NPROCESSORS_ONLN is a standard sysconf query with no preconditions.
        |_| unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) } as usize,
        |s| s.count() as usize,
    );
    // SAFETY: pid 0 queries the calling thread's scheduling policy.
    let policy = unsafe { libc::sched_getscheduler(0) };
    if uses_cpu_quota(policy) {
        // GNU has no quota if /proc is masked
        affinity.min(cgroups2_quota().unwrap_or(usize::MAX))
    } else {
        affinity
    }
}

fn uses_cpu_quota(policy: libc::c_int) -> bool {
    // GNU also uses affinity alone when sched_getscheduler fails (-1).
    !matches!(
        policy,
        -1 | libc::SCHED_FIFO | libc::SCHED_RR | libc::SCHED_DEADLINE
    )
}

// We cannot use std::thread::available_parallelism to mimic GNU's rounding...
fn cgroups2_quota() -> Option<usize> {
    let cgroups = read_to_string("/proc/self/cgroup").ok()?;
    // the path is everything after `0::`, so it may contain `:`
    let path = cgroups.lines().find_map(|line| line.strip_prefix("0::"))?;
    min_cgroup_quota(path)
}

/// Return the smallest CPU quota of the cgroup at `path` and its ancestors.
///
/// A quota set on any ancestor also limits the process, and a cgroup
/// whose `cpu.max` is missing or `max` sets no limit of its own.
fn min_cgroup_quota(path: &str) -> Option<usize> {
    let root = Path::new("/sys/fs/cgroup");
    let full = root.join(path.trim_start_matches('/'));
    full.ancestors()
        .take_while(|p| p.starts_with(root))
        .filter_map(|p| {
            read_to_string(p.join("cpu.max"))
                .ok()
                .as_deref()
                .and_then(parse_cpu_max)
        })
        .min()
}

/// Parse a `cpu.max` file (`$QUOTA $PERIOD`) into a number of CPUs.
///
/// Returns `None` for an unlimited (`max`) quota.
fn parse_cpu_max(cpu_max: &str) -> Option<usize> {
    let mut pair = cpu_max.split_whitespace();
    let quota = pair.next()?.parse::<usize>().ok()?;
    // kernel does not provide 0 period. But it seems GNU cares about it
    let period = pair.next()?.parse::<usize>().ok().filter(|&p| p > 0)?;
    // mimic GNU's rounding
    Some(quota.saturating_add(period / 2) / period)
}

#[test]
fn failed_scheduler_query_skips_quota() {
    assert!(!uses_cpu_quota(-1));
    assert!(uses_cpu_quota(libc::SCHED_OTHER));
}
