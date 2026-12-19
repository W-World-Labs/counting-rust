// Estimate once, before the first database mapping. redb fills the cache on
// demand. The WAL threshold is independent of the one-second time trigger.
use super::*;
const MIB: u64 = 1 << 20;

#[derive(Debug, PartialEq)]
pub(super) struct Budget {
    pub cache: usize,
    pub batch: u64,
}

fn plan(
    available: Option<u64>,
    instances: u64,
    requested: Option<&str>,
) -> std::result::Result<Budget, Error> {
    if instances == 0 {
        return Err("COUNTING_INSTANCES must be positive".into());
    }
    let share = available.unwrap_or(4096 * MIB) / instances / MIB;
    let cache = (share / 4).clamp(8, (usize::MAX as u64 / MIB) / 2);
    let batch = match requested {
        Some(value) => match value.parse::<u64>() {
            Ok(n @ 8..=256) => n,
            _ => return Err("Expected COUNTING_REDB_BATCH_MIB between 8 and 256".into()),
        },
        None if available.is_none() => (64 / instances).max(8),
        None => (share / 16).clamp(8, 256),
    };
    Ok(Budget {
        cache: (cache * MIB) as usize,
        batch: batch * MIB,
    })
}

#[cfg(any(target_os = "linux", test))]
fn headroom(root: &std::path::Path, cgroup: &str, mut free: u64) -> u64 {
    // A container may mount only its subtree. Always check the mount root.
    let relative = cgroup.trim_start_matches('/');
    let mut path = root.to_owned();
    if std::path::Path::new(relative)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        path.push(relative);
    }
    loop {
        let number = |name: &str| {
            fs::read_to_string(path.join(name))
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        };
        if let Some(limit) = ["memory.max", "memory.high"]
            .iter()
            .filter_map(|k| number(k))
            .min()
        {
            free = free.min(limit.saturating_sub(number("memory.current").unwrap_or(0)));
        }
        if path == root || !path.pop() {
            break;
        }
    }
    free
}

#[cfg(target_os = "linux")]
fn available() -> Option<u64> {
    let info = fs::read_to_string("/proc/meminfo").ok()?;
    let free = info
        .lines()
        .find_map(|s| s.strip_prefix("MemAvailable:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)?;
    let groups = fs::read_to_string("/proc/self/cgroup").ok()?;
    let group = groups.lines().find_map(|s| s.strip_prefix("0::"))?;
    Some(headroom(
        std::path::Path::new("/sys/fs/cgroup"),
        group,
        free,
    ))
}

#[cfg(not(target_os = "linux"))]
fn available() -> Option<u64> {
    None
}

pub(super) fn detect() -> std::result::Result<Budget, Error> {
    let setting = |key| match env::var(key) {
        Ok(v) => Ok(Some(v)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(e) => Err(e),
    };
    let instances = setting("COUNTING_INSTANCES")?
        .map(|v| v.parse::<u64>())
        .transpose()?
        .unwrap_or(1);
    let budget = plan(
        available(),
        instances,
        setting("COUNTING_REDB_BATCH_MIB")?.as_deref(),
    )?;
    eprintln!(
        "Counting redb cache_mib={} batch_mib={} instances={instances}",
        budget.cache as u64 / MIB,
        budget.batch / MIB
    );
    Ok(budget)
}

#[test]
fn scales_without_preallocating_or_extending_sync_interval() {
    assert_eq!(plan(None, 1, None).unwrap().batch, 64 * MIB);
    assert_eq!(plan(Some(1024 * MIB), 1, None).unwrap().cache, 256 << 20);
    assert_eq!(
        plan(Some(32768 * MIB), 8, None).unwrap(),
        Budget {
            cache: 1024 << 20,
            batch: 256 * MIB
        }
    );
    assert_eq!(
        plan(Some(32768 * MIB), 1, Some("8")).unwrap().batch,
        8 * MIB
    );
    for v in ["", "7", "257", "-1", "18446744073709551615"] {
        assert!(plan(None, 1, Some(v)).is_err());
    }
    assert!(plan(None, 0, None).is_err());
}

#[test]
fn respects_parent_limits_and_rejects_parent_traversal() {
    let base = env::temp_dir().join(id());
    fs::create_dir(&base).unwrap();
    fs::create_dir(base.join("leaf")).unwrap();
    fs::write(base.join("memory.max"), "1000").unwrap();
    fs::write(base.join("memory.current"), "150").unwrap();
    fs::write(base.join("leaf/memory.max"), "max").unwrap();
    fs::write(base.join("leaf/memory.high"), "900").unwrap();
    assert_eq!(headroom(&base, "/leaf", 2000), 850);
    fs::write(base.join("leaf/memory.current"), "400").unwrap();
    assert_eq!(headroom(&base, "/leaf", 2000), 500);
    assert_eq!(headroom(&base, "/../leaf", 2000), 850);
    assert_eq!(headroom(&base, "/leaf", 300), 300);
    fs::remove_dir_all(base).unwrap();
}

fn lanes(cpus: usize, cache: usize) -> usize {
    cpus.saturating_sub(1).min(cache / (64 << 20)).min(8)
}

pub(super) fn workers(cache: usize) -> std::result::Result<Option<rayon_core::ThreadPool>, Error> {
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let n = lanes(cpus, cache);
    eprintln!("Counting redb shard_workers={n}");
    if n == 0 {
        return Ok(None);
    }
    build(n)
}
pub(super) fn build(n: usize) -> std::result::Result<Option<rayon_core::ThreadPool>, Error> {
    Ok(Some(
        rayon_core::ThreadPoolBuilder::new()
            .num_threads(n)
            .thread_name(|i| format!("count-shard-{i}"))
            .build()?,
    ))
}

#[test]
fn workers_follow_cpu_and_memory_limits() {
    assert_eq!(lanes(1, 1024 << 20), 0);
    assert_eq!(lanes(256, 32 << 20), 0);
    assert_eq!(lanes(4, 256 << 20), 3);
    assert_eq!(lanes(256, 128 << 20), 2);
    assert_eq!(lanes(256, 1024 << 20), 8);
}
