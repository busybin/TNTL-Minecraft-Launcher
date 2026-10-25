//! Memory-advice policy for the launch settings slider.
//!
//! Band edges are fixed policy, not per-game data: a JVM under 1.5 GB cannot
//! host a modern Minecraft build, 2–6 GB is the normal green window, and an
//! allocation that would leave the OS less than ~4 GB drowns the machine.
//!
//! Reading the installed size stays outside this crate: Linux is safe to read
//! from `/proc` here, Windows queries `GetPhysicallyInstalledSystemMemory` in
//! the desktop shell (its crate allows the FFI call) and hands the number to
//! [`advice_from_total`].

/// Band edges for the slider, in MiB. Drawn as red before [`Self::green_min_mb`],
/// green up to [`Self::green_max_mb`], yellow up to [`Self::warn_max_mb`], red again.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct MemoryAdvice {
    /// Installed RAM, `None` when the machine refuses to say.
    pub total_mb: Option<u64>,
    /// Green band start: the smallest sane allocation.
    pub green_min_mb: u32,
    /// Green band end: the biggest allocation we call recommended.
    pub green_max_mb: u32,
    /// Yellow band end: works, but squeezes the system. Above it is red.
    pub warn_max_mb: u32,
    /// Top of the slider.
    pub limit_mb: u32,
}

/// Slider bounds: `0.25 GiB ..= 32 GiB`.
pub const SLIDER_LIMIT_MB: u32 = 32 * 1024;

/// Installed RAM in MiB on Linux, `None` elsewhere (the desktop shell asks
/// the OS directly and takes `advice_from_total` instead).
pub fn system_memory_mb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let info = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Compute the bands from a detected total. An unknown total pretends 16 GiB
/// so the slider still has sensible green and yellow zones.
pub fn advice_from_total(total_mb: Option<u64>) -> MemoryAdvice {
    let total = total_mb.unwrap_or(16 * 1024).max(4 * 1024) as u32;
    let green_max = (total / 2).clamp(2 * 1024, 6 * 1024);
    let warn = ((total - 4 * 1024).min(24 * 1024)).max(green_max + 2 * 1024);
    MemoryAdvice {
        total_mb,
        green_min_mb: 2 * 1024,
        green_max_mb: green_max,
        warn_max_mb: warn,
        limit_mb: SLIDER_LIMIT_MB,
    }
}

/// Bands for this machine, however the caller read the size.
pub fn advice() -> MemoryAdvice {
    advice_from_total(system_memory_mb())
}

/// Clamp a launch memory value into the slider range.
pub fn clamp_mb(mb: u32) -> u32 {
    mb.clamp(256, SLIDER_LIMIT_MB)
}
