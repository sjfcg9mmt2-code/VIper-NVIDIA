//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;
use std::sync::atomic::{AtomicU64, Ordering};
static COMPARE_POINT: AtomicU64 = AtomicU64::new(0);
static COMPARE_FILTERED: AtomicU64 = AtomicU64::new(0);

fn v11_shadow_filter() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_V11_SHADOW_FILTER").is_some_and(|v| v == "1"))
}

fn comparison_filter(filter: u32, enabled: bool) -> (u32, bool) {
    // Point min/mag comparison sampling only; retain the mip bit.
    let eligible = filter == 0x80 || filter == 0x81;
    (if eligible && enabled { filter | 0x14 } else { filter }, eligible)
}

static STATIC_COMPARE: AtomicU64 = AtomicU64::new(0);
static STATIC_PROMOTED: AtomicU64 = AtomicU64::new(0);
fn v113_static() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_V113_STATIC_SHADOW").is_some_and(|v| v == "1"))
}
// Lifetime census: sampler creation may finish before the first gameplay sample.
static V115_CENSUS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];
fn v115_class(filter: u32) -> usize {
    if filter & 0x180 != 0x80 { 0 }
    else if filter & 0x40 != 0 { 4 }
    else { match filter & 0x14 { 0 => 1, 0x14 => 3, _ => 2 } }
}
fn v115_note(filter: u32, immediate: bool) {
    if crate::host::v115_enabled("shadow") {
        let slot = v115_class(filter) + if immediate { 5 } else { 0 };
        V115_CENSUS[slot].fetch_add(1, Ordering::Relaxed);
    }
}
pub(crate) fn static_filter(filter: u32) -> u32 {
    v115_note(filter, true);
    let (after, eligible) = comparison_filter(filter, v113_static());
    if eligible { STATIC_COMPARE.fetch_add(1, Ordering::Relaxed); }
    if after != filter { STATIC_PROMOTED.fetch_add(1, Ordering::Relaxed); }
    after
}
pub(crate) fn v11_log(frames: f64) {
    if crate::host::v115_enabled("shadow") {
        let c = V115_CENSUS.each_ref().map(|x| x.load(Ordering::Relaxed));
        tracing::info!("V11.5 shadow lifetime: dynamic plain/point/mixed/linear/aniso {}/{}/{}/{}/{}; static {}/{}/{}/{}/{}; dynamic nonzero depth-filter field {}; enabled=true", c[0],c[1],c[2],c[3],c[4],c[5],c[6],c[7],c[8],c[9],c[10]);
    }
    tracing::info!("V11.3 static shadow samplers per frame: {:.2} point comparison, {:.2} promoted; enabled={}",
        STATIC_COMPARE.swap(0, Ordering::Relaxed) as f64 / frames,
        STATIC_PROMOTED.swap(0, Ordering::Relaxed) as f64 / frames, v113_static());
    tracing::info!("V11 shadow samplers per frame: {:.2} point comparison descriptions, {:.2} promoted to linear PCF; enabled={}",
        COMPARE_POINT.swap(0, Ordering::Relaxed) as f64 / frames,
        COMPARE_FILTERED.swap(0, Ordering::Relaxed) as f64 / frames, v11_shadow_filter());
}

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        let min_lod = finite_lod(self.min_lod, 0.0);
        // Without a mip filter the console clamps sampling to `min_lod`.
        let max_lod = if self.mip == 0 {
            min_lod
        } else {
            finite_lod(self.max_lod, min_lod).max(min_lod)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: address_mode(self.address[0]),
            AddressV: address_mode(self.address[1]),
            AddressW: address_mode(self.address[2]),
            MipLODBias: if self.bias.is_nan() {
                0.0
            } else {
                self.bias
                    .clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
            },
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: if reduction == 1 {
                D3D12_COMPARISON_FUNC(self.compare as i32)
            } else {
                D3D12_COMPARISON_FUNC_NEVER
            },
            BorderColor: self.border,
            MinLOD: min_lod,
            MaxLOD: max_lod,
        }
    }
}

/// Maps a console address mode (`1..=5`) to host D3D12, falling back to `CLAMP`.
fn address_mode(mode: u32) -> D3D12_TEXTURE_ADDRESS_MODE {
    match mode {
        1..=5 => D3D12_TEXTURE_ADDRESS_MODE(mode as i32),
        _ => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    }
}

/// Sanitizes an LOD bound for D3D12, substituting `fallback` for `NaN` and clamping infinities.
fn finite_lod(value: f32, fallback: f32) -> f32 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(-D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX)
    }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    let mut desc = Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host();
    let before = desc.Filter.0 as u32;
    if crate::host::v116_enabled("shadow") {
        // A nonzero depth-filter enum is not evidence that SampleCmp is used.
        static SEEN: std::sync::Mutex<Vec<[u32; 8]>> = std::sync::Mutex::new(Vec::new());
        crate::host::v116_count(7, 1);
        let key = [words[0], words[1], words[2], words[3], words[4], words[5], words[16], before];
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.contains(&key) {
            if seen.len() < 64 {
                seen.push(key);
                crate::host::v116_count(8, 1);
                tracing::info!(flags=words[0], mag=words[1], min=words[2], mip=words[3], depth_filter=words[4],
                    reduction=words[5], compare=words[16], host_filter=before, "V11.6 shadow raw sampler fields");
            } else { crate::host::v116_count(9, 1); }
        }
    }
    v115_note(before, false);
    if crate::host::v115_enabled("shadow") && words[4] != 0 {
        V115_CENSUS[10].fetch_add(1, Ordering::Relaxed);
    }
    let (after, eligible) = comparison_filter(before, v11_shadow_filter());
    if eligible { COMPARE_POINT.fetch_add(1, Ordering::Relaxed); }
    if after != before {
        COMPARE_FILTERED.fetch_add(1, Ordering::Relaxed);
        desc.Filter = D3D12_FILTER(after as i32);
    }
    desc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v115_census_distinguishes_comparison_modes() {
        for (filter, class) in [(0x00,0),(0x55,0),(0x100,0),(0x180,0),(0x80,1),(0x81,1),(0x84,2),(0x90,2),(0x95,3),(0xd5,4)] {
            assert_eq!(v115_class(filter), class);
        }
    }
    #[test]
    fn v11_filter_only_changes_point_comparison() {
        for f in 0..512 {
            assert_eq!(comparison_filter(f, false).0, f);
            let expected = if f == 0x80 || f == 0x81 { f | 0x14 } else { f };
            assert_eq!(comparison_filter(f, true).0, expected);
        }
    }

    #[test]
    fn console_descriptions_decode() {
        let mut w = [0u32; 27];
        w[1] = 1; // bilinear magnification
        w[2] = 0; // point minification
        w[3] = 2; // linear mips
        w[6..9].copy_from_slice(&[3, 3, 3]);
        w[10] = 1000.0f32.to_bits();
        let d = console(&w);
        assert_eq!(d.Filter.0, 0x5, "min point, mag and mip linear");
        assert_eq!(d.AddressW, D3D12_TEXTURE_ADDRESS_MODE_CLAMP);
        assert_eq!(d.MaxLOD, 1000.0);
        // A less-or-equal test makes a comparison sampler; never does not.
        w[16] = 4;
        assert_eq!(console(&w).Filter.0, 0x85);
        assert_eq!(console(&w).ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
        w[16] = 1;
        assert_eq!(console(&w).Filter.0, 0x5);
    }

    #[test]
    fn mip_none_clamps_to_min_lod_and_inverted_lod_range_clamps() {
        let mut w = [0u32; 27];
        w[3] = 0; // mip none
        w[9] = 3.0f32.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (3.0, 3.0));

        w[9] = f32::NAN.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, 0.0));

        w[9] = f32::INFINITY.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX));

        w[3] = 2; // linear mips
        w[9] = 4.0f32.to_bits();
        w[10] = 1.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (4.0, 4.0));

        w[9] = f32::NAN.to_bits();
        w[10] = f32::INFINITY.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, D3D12_FLOAT32_MAX));

        w[9] = 2.5f32.to_bits();
        w[10] = f32::NAN.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (2.5, 2.5));

        w[9] = f32::NEG_INFINITY.to_bits();
        w[10] = f32::NEG_INFINITY.to_bits();
        let d = console(&w);
        assert_eq!(
            (d.MinLOD, d.MaxLOD),
            (-D3D12_FLOAT32_MAX, -D3D12_FLOAT32_MAX)
        );
    }

    #[test]
    fn bias_address_and_comparison_stay_in_host_bounds() {
        let mut w = [0u32; 27];
        w[6..9].copy_from_slice(&[0, 6, 3]);
        w[11] = 24.0f32.to_bits();
        w[16] = 99;
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MAX);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [D3D12_TEXTURE_ADDRESS_MODE_CLAMP; 3]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = (-24.0f32).to_bits();
        w[5] = 1; // minimum reduction
        w[16] = 4; // less-or-equal, ignored when reduction != 1
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = f32::NAN.to_bits();
        w[5] = 0; // plain mode, reduction == 1 from compare == 4
        w[6..9].copy_from_slice(&[1, 4, 5]);
        w[16] = 4;
        let d = console(&w);
        assert_eq!(d.MipLODBias, 0.0);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [
                D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                D3D12_TEXTURE_ADDRESS_MODE_BORDER,
                D3D12_TEXTURE_ADDRESS_MODE_MIRROR_ONCE,
            ]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
    }
}
