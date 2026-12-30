//! Bounded independent CPU jobs. Publish results in input order.
use std::{
    io,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
pub(crate) fn limit() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(12)
}
pub(crate) fn map<I: Sync, O: Send>(
    items: &[I],
    max: usize,
    f: impl Fn(&I) -> O + Sync,
) -> io::Result<Vec<O>> {
    let n = items.len().min(max.clamp(1, limit()));
    if n <= 1 {
        return Ok(items.iter().map(f).collect());
    }
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..n {
            handles.push(thread::Builder::new().spawn_scoped(scope, || {
                let mut out = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    out.push((i, f(item)))
                }
                out
            })?);
        }
        let mut results: Vec<_> = (0..items.len()).map(|_| None).collect();
        for h in handles {
            for (i, v) in h
                .join()
                .map_err(|_| io::Error::other("Import worker failed"))?
            {
                results[i] = Some(v);
            }
        }
        Ok(results.into_iter().map(Option::unwrap).collect())
    })
}
#[test]
fn ordered_jobs() {
    let jobs = (0..1000).collect::<Vec<_>>();
    for n in [1, 12, 100] {
        assert_eq!(map(&jobs, n, |&x| x).unwrap(), jobs);
    }
    assert!(map(&[] as &[u8], 12, |x| *x).unwrap().is_empty());
    assert!((1..=12).contains(&limit()));
}
