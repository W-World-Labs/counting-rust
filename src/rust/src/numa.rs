// Apply placement before Tokio, the database and the first checkpoint start.
// Never widen the inherited CPU set or replace an existing memory policy.
use std::{collections::BTreeSet, io};

fn list(input: &str) -> io::Result<BTreeSet<usize>> {
    let mut set = BTreeSet::new();
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    for part in input.trim().split(',') {
        let (lo, hi) = part.split_once('-').unwrap_or((part, part));
        let lo: usize = lo.parse().map_err(|_| invalid())?;
        let hi: usize = hi.parse().map_err(|_| invalid())?;
        if lo > hi || hi >= 65536 {
            return Err(invalid());
        }
        set.extend(lo..=hi);
    }
    Ok(set)
}

fn choose(
    allowed: &BTreeSet<usize>,
    nodes: impl IntoIterator<Item = (usize, BTreeSet<usize>)>,
) -> Option<(usize, Vec<usize>)> {
    nodes
        .into_iter()
        .filter_map(|(id, cpus)| {
            let shared: Vec<_> = allowed.intersection(&cpus).copied().collect();
            (!shared.is_empty()).then_some((id, shared))
        })
        .max_by_key(|(id, cpus)| (cpus.len(), std::cmp::Reverse(*id)))
}

fn cpu_mask(cpus: &[usize]) -> Vec<usize> {
    let bits = usize::BITS as usize;
    let mut words = vec![0; cpus.iter().max().copied().unwrap_or(0) / bits + 1];
    for &cpu in cpus {
        words[cpu / bits] |= 1 << (cpu % bits);
    }
    words
}

#[test]
fn handles_high_cpu_ids() {
    let mask = cpu_mask(&[0, 63, 128, 255, 2048]);
    let bits = usize::BITS as usize;
    for cpu in 0..=2048 {
        assert_eq!(
            mask[cpu / bits] & (1 << (cpu % bits)) != 0,
            matches!(cpu, 0 | 63 | 128 | 255 | 2048)
        );
    }
}

#[cfg(target_os = "linux")]
fn prefer_local(id: usize) -> bool {
    let mut current: libc::c_int = 0;
    // SAFETY: mode points to one writable int. A null nodemask requests just
    // the policy mode. Seccomp may deny both calls, so memory is best effort.
    let rc = unsafe {
        libc::syscall(
            libc::SYS_get_mempolicy,
            &mut current,
            std::ptr::null::<libc::c_ulong>(),
            0usize,
            0usize,
            0usize,
        )
    };
    if rc != 0 || current != 0 {
        return false;
    }
    const PREFERRED: libc::c_long = 1;
    let bits = libc::c_ulong::BITS as usize;
    let mut mask = vec![0 as libc::c_ulong; id / bits + 1];
    mask[id / bits] |= 1 << (id % bits);
    // SAFETY: the mask covers the low id+1 bits and lives through the syscall.
    unsafe { libc::syscall(libc::SYS_set_mempolicy, PREFERRED, mask.as_ptr(), id + 1) == 0 }
}

#[cfg(target_os = "linux")]
fn bind(requested: Option<usize>) -> io::Result<()> {
    use std::fs;
    let status = fs::read_to_string("/proc/thread-self/status")?;
    let permitted = |key| {
        list(
            status
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .unwrap_or(""),
        )
    };
    let allowed = permitted("Cpus_allowed_list:")?;
    let mems = permitted("Mems_allowed_list:")?;
    let root = "/sys/devices/system/node";
    let online = list(&fs::read_to_string(format!("{root}/online"))?)?;
    if requested.is_none() && online.len() == 1 {
        return Ok(());
    }
    let mut nodes = Vec::new();
    for &id in online.intersection(&mems) {
        if requested.is_none_or(|n| n == id) {
            let text = fs::read_to_string(format!("{root}/node{id}/cpulist"))?;
            if !text.trim().is_empty() {
                nodes.push((id, list(&text)?));
            }
        }
    }
    let (id, cpus) = choose(&allowed, nodes)
        .ok_or_else(|| io::Error::other("No allowed CPUs on requested NUMA node"))?;
    // Some musl targets expose CPU_SETSIZE=128, even on hosts with 256 CPUs.
    let mask = cpu_mask(&cpus);
    // SAFETY: pid 0 selects the caller only. The kernel reads exactly the
    // provided byte length from this word-aligned, live buffer.
    let rc = unsafe {
        libc::syscall(
            libc::SYS_sched_setaffinity,
            0usize,
            std::mem::size_of_val(mask.as_slice()),
            mask.as_ptr(),
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let memory = if prefer_local(id) {
        "preferred"
    } else {
        "inherited"
    };
    eprintln!(
        "Counting NUMA node={id} CPUs={} memory={memory}",
        cpus.len()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn configure() -> Result<(), Box<dyn std::error::Error>> {
    let setting = match std::env::var("COUNTING_NUMA") {
        Err(std::env::VarError::NotPresent) => "auto".to_owned(),
        value => value?,
    };
    match setting.as_str() {
        "off" => (),
        "auto" => {
            if let Err(e) = bind(None) {
                eprintln!("Counting NUMA unavailable, keeping inherited affinity ({e})");
            }
        }
        value => {
            bind(Some(value.parse().map_err(
                |_| "Expected COUNTING_NUMA=auto, off or a node ID",
            )?))?
        }
    }
    Ok(())
}

#[test]
fn affinity_stays_inside_inherited_set() {
    let allowed = list("2-3,8-11").unwrap();
    let nodes = || [(0, list("0-7").unwrap()), (1, list("8-15").unwrap())];
    assert_eq!(choose(&allowed, nodes()), Some((1, vec![8, 9, 10, 11])));
    assert_eq!(choose(&list("1,8").unwrap(), nodes()), Some((0, vec![1])));
    assert_eq!(choose(&list("17").unwrap(), nodes()), None);
    for s in ["", "2-1", "1,", "0-65536"] {
        assert!(list(s).is_err());
    }
}
