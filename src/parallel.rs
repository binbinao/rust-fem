//! Ordered, bounded-memory parallel execution helpers for core assembly loops.
//!
//! Parallel work is split into independent per-element computations whose
//! results are merged deterministically in element order. This keeps serial and
//! parallel assembly numerically equivalent and independent of thread schedule.
//! Thread counts follow standard `rayon` defaults and `RAYON_NUM_THREADS`; no
//! global mutable state is stored here.

use rayon::prelude::*;

use crate::error::FemError;

/// Execution policy for independent element/Gauss loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Parallelism {
    /// Process elements sequentially in mesh order.
    #[cfg_attr(not(test), allow(dead_code))]
    Serial,
    /// Process elements with `rayon` when enough independent work is available.
    #[default]
    Parallel,
}

/// Below this many elements the rayon scheduling overhead is not worthwhile.
const MIN_PARALLEL_ITEMS: usize = 32;

/// Elements processed per rayon thread in one bounded merge batch.
const ITEMS_PER_THREAD_BATCH: usize = 64;

/// Run `compute` for every item and merge results strictly in input order.
///
/// The parallel path processes bounded batches of elements, collecting ordered
/// per-element results with an indexed `rayon` iterator and then merging them
/// sequentially by element index. Errors from the earliest failing element are
/// returned, matching serial error order.
pub(crate) fn process_ordered<T, R, C, M>(
    items: &[T],
    parallelism: Parallelism,
    compute: C,
    mut merge: M,
) -> Result<(), FemError>
where
    T: Sync,
    R: Send,
    C: Fn(&T, usize) -> Result<R, FemError> + Sync + Send,
    M: FnMut(usize, R) -> Result<(), FemError>,
{
    let use_parallel = parallelism == Parallelism::Parallel && items.len() >= MIN_PARALLEL_ITEMS;
    if !use_parallel {
        for (index, item) in items.iter().enumerate() {
            let result = compute(item, index)?;
            merge(index, result)?;
        }
        return Ok(());
    }

    let threads = rayon::current_num_threads().max(1);
    let batch_size = threads
        .saturating_mul(ITEMS_PER_THREAD_BATCH)
        .max(MIN_PARALLEL_ITEMS);
    let mut start = 0usize;
    while start < items.len() {
        let end = (start + batch_size).min(items.len());
        let batch = &items[start..end];
        let results: Vec<Result<R, FemError>> = batch
            .par_iter()
            .enumerate()
            .map(|(offset, item)| compute(item, start + offset))
            .collect();
        for (offset, result) in results.into_iter().enumerate() {
            merge(start + offset, result?)?;
        }
        start = end;
    }
    Ok(())
}
