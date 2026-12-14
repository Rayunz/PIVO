//! Streaming policy for the active adapter. Only affects speculative work and idle data.
fn preload_for(vram: u64, low: bool) -> u64 {
    match (vram, low) {
        (1.., true) if vram < 7 << 30 => 16,
        (_, true) => 32,
        (1.., false) if vram < 7 << 30 => 128,
        (1.., false) if vram < 9 << 30 => 192,
        _ => 512,
    }
}

pub(crate) fn preload_limit(low: bool) -> u64 {
    static VRAM: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let bytes = VRAM.get().copied().unwrap_or_else(|| {
        crate::host::host().map_or(0, |host| *VRAM.get_or_init(|| host.adapter_memory()))
    });
    preload_for(bytes, low)
}

pub(crate) fn idle_cache(default: u64, budget: u64, free: u64) -> u64 {
    // Use spare room on large adapters for textures released while driving.
    // Never resurrect a cache disabled by pressure. Keep 1 GiB in reserve.
    if budget >= 12 << 30 && default != 0 {
        return default + (free.saturating_sub(1 << 30) / 2).min(512 << 20);
    }
    if budget == 0 || budget >= 10 << 30 {
        return default;
    }
    let ceiling = if budget < 6500 << 20 { 160 } else { 224 };
    default.min(ceiling << 20).min(free / 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_scales_without_a_model_name() {
        for gib in [4, 6, 8, 12, 16] {
            let bytes = gib << 30;
            assert!(preload_for(bytes, true) < preload_for(bytes, false));
            assert!(preload_for(bytes, false) <= preload_for(bytes + (1 << 30), false));
            assert_eq!(idle_cache(0, bytes, bytes), 0);
        }
        assert_eq!(idle_cache(512 << 20, 6 << 30, 256 << 20), 64 << 20);
        assert_eq!(idle_cache(512 << 20, 16 << 30, 4 << 30), 1024 << 20);
        assert_eq!(idle_cache(512 << 20, 16 << 30, 1536 << 20), 768 << 20);
        assert_eq!(idle_cache(512 << 20, 16 << 30, 768 << 20), 512 << 20);
    }
}
