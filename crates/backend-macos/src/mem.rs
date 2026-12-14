//! Memory figures from Mach page counts.

use crate::os::VmPages;

/// Approximates Linux's MemAvailable: free + inactive + speculative + purgeable pages. macOS
/// can also reclaim part of the compressor and file cache, so this errs on the low side.
pub fn available_bytes(p: &VmPages) -> u64 {
    (p.free + p.inactive + p.speculative + p.purgeable) * p.page_size
}

pub fn used_bytes(p: &VmPages) -> u64 {
    p.total_bytes.saturating_sub(available_bytes(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::VmPages;

    #[test]
    fn available_is_free_inactive_speculative_purgeable() {
        let p = VmPages { page_size: 16384, total_bytes: 1 << 34, free: 10, inactive: 20, speculative: 3, purgeable: 1 };
        assert_eq!(available_bytes(&p), 34 * 16384);
        assert_eq!(used_bytes(&p), (1 << 34) - 34 * 16384);
    }
}
