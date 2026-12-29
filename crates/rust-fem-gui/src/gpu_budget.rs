//! Pure performance budgets and soft warnings for large meshes.

pub(crate) const GPU_CHUNK_LIMIT_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const LARGE_GPU_DATA_LIMIT_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const LARGE_DOMAIN_ELEMENT_LIMIT: usize = 500_000;

/// Estimated steady-state GPU bytes for node-indexed positions/scalars/
/// displacement plus u32 triangle indices.
pub(crate) fn estimate_gpu_bytes(node_count: usize, triangle_count: usize) -> u64 {
    (node_count as u64)
        .saturating_mul(28)
        .saturating_add((triangle_count as u64).saturating_mul(12))
}

/// Soft warnings are non-blocking diagnostics; rendering still proceeds.
pub(crate) fn large_mesh_warnings(
    domain_cell_count: usize,
    node_count: usize,
    triangle_count: usize,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if domain_cell_count > LARGE_DOMAIN_ELEMENT_LIMIT {
        warnings.push(format!(
            "大型 Mesh：{domain_cell_count} 个域单元超过 {LARGE_DOMAIN_ELEMENT_LIMIT} 软限制；继续渲染"
        ));
    }
    let gpu_bytes = estimate_gpu_bytes(node_count, triangle_count);
    if gpu_bytes > LARGE_GPU_DATA_LIMIT_BYTES {
        let mib = gpu_bytes as f64 / (1024.0 * 1024.0);
        warnings.push(format!(
            "大型 Mesh：预计 GPU 数据 {mib:.1} MiB 超过 {} MiB 软限制；继续渲染",
            LARGE_GPU_DATA_LIMIT_BYTES / (1024 * 1024)
        ));
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_warn_only_above_soft_thresholds() {
        assert!(large_mesh_warnings(LARGE_DOMAIN_ELEMENT_LIMIT, 100, 100).is_empty());
        let domain = large_mesh_warnings(LARGE_DOMAIN_ELEMENT_LIMIT + 1, 100, 100);
        assert_eq!(domain.len(), 1);
        assert!(domain[0].contains("大型 Mesh："));
        assert!(domain[0].contains("继续渲染"));

        let node_count = (LARGE_GPU_DATA_LIMIT_BYTES as usize / 28) + 1;
        let gpu = large_mesh_warnings(1, node_count, 0);
        assert_eq!(gpu.len(), 1);
        assert!(gpu[0].contains("预计 GPU 数据"));
    }

    #[test]
    fn gpu_estimate_adds_node_and_triangle_storage() {
        assert_eq!(estimate_gpu_bytes(0, 0), 0);
        assert_eq!(estimate_gpu_bytes(1000, 2000), 28_000 + 24_000);
    }
}
