// ============================================================================
// shaders.rs — Ultra-Fast Multi-Core SIMD + L1-LUT Video Shader Engine
//   • Split-Screen Compare (Raw vs Shader + Live Color Grading)
//   • Zero inner-loop integer divisions (256-entry L1 LUTs + fixed-point >> 8)
//   • Parallel multi-core row striping via std::thread::scope (zero extra crates)
//   • 4-Edge Ambilight, 3-Channel RGB/Luma Parade & 32×32 Cb/Cr Vectorscope
// ============================================================================

use std::ops::{Deref, DerefMut};
use std::sync::Mutex;
use std::time::Instant;

const MAX_POOL_BUFFERS: usize = 6;
const MAX_POOLED_BYTES: usize = 64 * 1024 * 1024;
static BGRA_POOL: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

/// Safe-Rust pooled BGRA buffer returned to `BGRA_POOL` automatically on drop
/// (e.g. when `cairo::ImageSurface` releases the previous video frame).
pub struct PooledBgra {
    buf: Option<Vec<u8>>,
    len: usize,
}

impl PooledBgra {
    fn take(len: usize) -> Self {
        let mut pool = BGRA_POOL.lock().unwrap_or_else(|e| e.into_inner());
        let mut chosen = if let Some(idx) = pool.iter().position(|v| v.len() == len) {
            pool.swap_remove(idx)
        } else {
            pool.pop().unwrap_or_default()
        };
        drop(pool);
        if chosen.len() != len {
            chosen.resize(len, 0);
        }
        Self {
            buf: Some(chosen),
            len,
        }
    }
}

impl Deref for PooledBgra {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &[u8] {
        &self.buf.as_deref().unwrap_or(&[])[..self.len]
    }
}

impl DerefMut for PooledBgra {
    #[inline]
    fn deref_mut(&mut self) -> &mut [u8] {
        let len = self.len;
        &mut self.buf.as_deref_mut().unwrap_or(&mut [])[..len]
    }
}

impl AsRef<[u8]> for PooledBgra {
    #[inline]
    fn as_ref(&self) -> &[u8] {
        self.deref()
    }
}

impl AsMut<[u8]> for PooledBgra {
    #[inline]
    fn as_mut(&mut self) -> &mut [u8] {
        self.deref_mut()
    }
}

impl Drop for PooledBgra {
    fn drop(&mut self) {
        if let Some(buf) = self.buf.take() {
            if buf.capacity() <= MAX_POOLED_BYTES {
                let mut pool = BGRA_POOL.lock().unwrap_or_else(|e| e.into_inner());
                if pool.len() < MAX_POOL_BUFFERS {
                    pool.push(buf);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum VulkanShaderMode {
    HdrCinema = 0,
    CyberCrt = 1,
    ThermalVision = 2,
    NeonEdge = 3,
    PureBypass = 4,
}

impl VulkanShaderMode {
    pub fn next(self) -> Self {
        match self {
            Self::HdrCinema => Self::CyberCrt,
            Self::CyberCrt => Self::ThermalVision,
            Self::ThermalVision => Self::NeonEdge,
            Self::NeonEdge => Self::PureBypass,
            Self::PureBypass => Self::HdrCinema,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HdrCinema => "HDR Cinema",
            Self::CyberCrt => "Cyber CRT",
            Self::ThermalVision => "Thermal IR",
            Self::NeonEdge => "Neon Edge",
            Self::PureBypass => "Direct Raw",
        }
    }

    pub fn short_name(self) -> &'static str {
        self.label()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShaderConfig {
    pub mode: VulkanShaderMode,
    pub accent_u8: (u8, u8, u8),
    pub split_enabled: bool,
    pub split_ratio: f32, // 0.05..=0.95
    pub brightness: f32,  // -0.5..=0.5 (0.0 neutral)
    pub contrast: f32,    // 0.5..=2.0  (1.0 neutral)
    pub saturation: f32,  // 0.0..=2.5  (1.0 neutral)
    pub sharpen: f32,     // 0.0..=2.0  (0.0 neutral)
}

impl Default for ShaderConfig {
    fn default() -> Self {
        Self {
            mode: VulkanShaderMode::HdrCinema,
            accent_u8: (0, 240, 255),
            split_enabled: false,
            split_ratio: 0.5,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            sharpen: 0.0,
        }
    }
}

impl ShaderConfig {
    #[inline]
    pub fn has_grading(&self) -> bool {
        self.brightness.abs() > 0.005
            || (self.contrast - 1.0).abs() > 0.01
            || (self.saturation - 1.0).abs() > 0.01
            || self.sharpen > 0.01
    }
}

/// Independent 4-sided Ambilight edge colors (Top, Bottom, Left, Right) in `0.0..=1.0`.
#[derive(Clone, Copy, Debug)]
pub struct AmbilightEdges {
    pub top: (f64, f64, f64),
    pub bottom: (f64, f64, f64),
    pub left: (f64, f64, f64),
    pub right: (f64, f64, f64),
}

impl Default for AmbilightEdges {
    fn default() -> Self {
        Self {
            top: (0.0, 0.72, 0.95),
            bottom: (0.45, 0.15, 0.85),
            left: (0.0, 0.82, 0.98),
            right: (0.80, 0.22, 0.90),
        }
    }
}

impl AmbilightEdges {
    pub fn lerp_toward(&mut self, target: AmbilightEdges, alpha: f64) {
        let mix = |a: (f64, f64, f64), b: (f64, f64, f64)| {
            (
                a.0 * (1.0 - alpha) + b.0 * alpha,
                a.1 * (1.0 - alpha) + b.1 * alpha,
                a.2 * (1.0 - alpha) + b.2 * alpha,
            )
        };
        self.top = mix(self.top, target.top);
        self.bottom = mix(self.bottom, target.bottom);
        self.left = mix(self.left, target.left);
        self.right = mix(self.right, target.right);
    }
}

pub struct ProcessedFrame {
    pub width: i32,
    pub height: i32,
    pub stride: i32,
    pub bgra: PooledBgra,
    pub ambilight: AmbilightEdges,
    pub r_bins: [f32; 32],
    pub g_bins: [f32; 32],
    pub b_bins: [f32; 32],
    pub luma_bins: [f32; 32],
    pub vector_bins: [[u8; 32]; 32],
    pub shader_ms: f32,
}

#[derive(Default)]
struct EdgeAcc {
    r: u64,
    g: u64,
    b: u64,
    n: u64,
}

impl EdgeAcc {
    #[inline(always)]
    fn add(&mut self, r: i32, g: i32, b: i32) {
        self.r += r as u64;
        self.g += g as u64;
        self.b += b as u64;
        self.n += 1;
    }

    fn avg_vibrant(&self) -> (f64, f64, f64) {
        if self.n == 0 {
            return (0.08, 0.18, 0.35);
        }
        let d = self.n as f64 * 255.0;
        let mut r = self.r as f64 / d;
        let mut g = self.g as f64 / d;
        let mut b = self.b as f64 / d;
        let avg = (r + g + b) / 3.0;
        r = (avg + (r - avg) * 1.45).clamp(0.04, 1.0);
        g = (avg + (g - avg) * 1.45).clamp(0.04, 1.0);
        b = (avg + (b - avg) * 1.45).clamp(0.04, 1.0);
        (r, g, b)
    }
}

/// Builds a 256-entry L1-cache tone LUT combining base scale/offset + user contrast & brightness.
fn build_tone_lut(base_scale: f32, base_offset: f32, user_contrast: f32, user_bright: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let bright_px = user_bright * 255.0;
    for i in 0..256 {
        let base = ((i as f32 - 128.0) * base_scale + base_offset).clamp(0.0, 255.0);
        let graded = ((base - 128.0) * user_contrast + 128.0 + bright_px).clamp(0.0, 255.0);
        lut[i] = graded.round() as u8;
    }
    lut
}

fn build_linear_lut(gain: f32, user_contrast: f32, user_bright: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let bright_px = user_bright * 255.0;
    for i in 0..256 {
        let base = (i as f32 * gain).clamp(0.0, 255.0);
        let graded = ((base - 128.0) * user_contrast + 128.0 + bright_px).clamp(0.0, 255.0);
        lut[i] = graded.round() as u8;
    }
    lut
}

/// Builds a complete 256-entry BGRA FLIR thermal palette LUT with user grading baked in.
fn build_thermal_lut(cfg: &ShaderConfig) -> [[u8; 4]; 256] {
    let mut lut = [[0u8; 4]; 256];
    let bright_px = cfg.brightness * 255.0;
    for luma in 0..256 {
        let l = luma as i32;
        let (r0, g0, b0) = if l < 64 {
            let t = l * 4;
            (18 + t / 5, t / 4, 80 + t * 2 / 3)
        } else if l < 128 {
            let t = (l - 64) * 4;
            (10, 64 + t * 3 / 4, 245 - t / 2)
        } else if l < 192 {
            let t = (l - 128) * 4;
            (t, 250 - t / 5, 115 - t / 2)
        } else {
            let t = (l - 192) * 4;
            (255, (205 - t / 2).max(40), t)
        };

        let mut rf = r0.clamp(0, 255) as f32;
        let mut gf = g0.clamp(0, 255) as f32;
        let mut bf = b0.clamp(0, 255) as f32;

        if (cfg.saturation - 1.0).abs() > 0.01 {
            let y = 0.299 * rf + 0.587 * gf + 0.114 * bf;
            rf = y + (rf - y) * cfg.saturation;
            gf = y + (gf - y) * cfg.saturation;
            bf = y + (bf - y) * cfg.saturation;
        }
        rf = ((rf - 128.0) * cfg.contrast + 128.0 + bright_px).clamp(0.0, 255.0);
        gf = ((gf - 128.0) * cfg.contrast + 128.0 + bright_px).clamp(0.0, 255.0);
        bf = ((bf - 128.0) * cfg.contrast + 128.0 + bright_px).clamp(0.0, 255.0);

        lut[luma] = [bf.round() as u8, gf.round() as u8, rf.round() as u8, 255];
    }
    lut
}

/// Processes a contiguous band of rows `[y_start..y_end)` into `band_dst` with zero inner divisions.
#[allow(clippy::too_many_arguments)]
fn process_row_band(
    y_start: usize,
    y_end: usize,
    wu: usize,
    hu: usize,
    in_stride: usize,
    out_stride: usize,
    raw_bgra: &[u8],
    band_dst: &mut [u8],
    split_x: usize,
    cfg: &ShaderConfig,
    lut_r: &[u8; 256],
    lut_g: &[u8; 256],
    lut_b: &[u8; 256],
    lut_r_scan: &[u8; 256],
    lut_g_scan: &[u8; 256],
    lut_b_scan: &[u8; 256],
    thermal_lut: &[[u8; 4]; 256],
) {
    let sat_q8 = (cfg.saturation * 256.0).round() as i32;
    let sharp_q8 = (cfg.sharpen * 128.0).round() as i32;
    let has_sat = (cfg.saturation - 1.0).abs() > 0.01;
    let has_grade_tone = cfg.brightness.abs() > 0.005 || (cfg.contrast - 1.0).abs() > 0.01;

    match cfg.mode {
        VulkanShaderMode::PureBypass if !cfg.has_grading() => {
            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                dst.copy_from_slice(src);
            }
        }
        VulkanShaderMode::PureBypass => {
            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                if split_x > 0 {
                    dst[..split_x * 4].copy_from_slice(&src[..split_x * 4]);
                }
                let start = split_x;
                let inner_start = start.max(1);
                let inner_end = wu.saturating_sub(1);

                // Edge pixel x = 0 if needed
                if start == 0 && wu > 0 {
                    let b = src[0] as i32;
                    let g = src[1] as i32;
                    let r = src[2] as i32;
                    let (rr, gg, bb) = if has_sat {
                        let luma = (r * 77 + g * 150 + b * 29) >> 8;
                        (
                            (luma + (((r - luma) * sat_q8) >> 8)).clamp(0, 255),
                            (luma + (((g - luma) * sat_q8) >> 8)).clamp(0, 255),
                            (luma + (((b - luma) * sat_q8) >> 8)).clamp(0, 255),
                        )
                    } else {
                        (r, g, b)
                    };
                    dst[0] = lut_b[bb as usize];
                    dst[1] = lut_g[gg as usize];
                    dst[2] = lut_r[rr as usize];
                    dst[3] = 255;
                }

                // Bulk branchless interior pixels
                if inner_start < inner_end {
                    let dst_mid = &mut dst[inner_start * 4..inner_end * 4];
                    if sharp_q8 > 0 {
                        for (i, dpx) in dst_mid.chunks_exact_mut(4).enumerate() {
                            let si = (inner_start + i) * 4;
                            let mut b = src[si] as i32;
                            let mut g = src[si + 1] as i32;
                            let mut r = src[si + 2] as i32;
                            let lb = (src[si - 4] as i32 + src[si + 4] as i32) >> 1;
                            let lg = (src[si - 3] as i32 + src[si + 5] as i32) >> 1;
                            let lr = (src[si - 2] as i32 + src[si + 6] as i32) >> 1;
                            b += ((b - lb) * sharp_q8) >> 8;
                            g += ((g - lg) * sharp_q8) >> 8;
                            r += ((r - lr) * sharp_q8) >> 8;
                            if has_sat {
                                let luma = (r * 77 + g * 150 + b * 29) >> 8;
                                r = luma + (((r - luma) * sat_q8) >> 8);
                                g = luma + (((g - luma) * sat_q8) >> 8);
                                b = luma + (((b - luma) * sat_q8) >> 8);
                            }
                            dpx[0] = lut_b[b.clamp(0, 255) as usize];
                            dpx[1] = lut_g[g.clamp(0, 255) as usize];
                            dpx[2] = lut_r[r.clamp(0, 255) as usize];
                            dpx[3] = 255;
                        }
                    } else if has_sat {
                        let src_mid = &src[inner_start * 4..inner_end * 4];
                        for (spx, dpx) in src_mid.chunks_exact(4).zip(dst_mid.chunks_exact_mut(4)) {
                            let b = spx[0] as i32;
                            let g = spx[1] as i32;
                            let r = spx[2] as i32;
                            let luma = (r * 77 + g * 150 + b * 29) >> 8;
                            let rr = (luma + (((r - luma) * sat_q8) >> 8)).clamp(0, 255) as usize;
                            let gg = (luma + (((g - luma) * sat_q8) >> 8)).clamp(0, 255) as usize;
                            let bb = (luma + (((b - luma) * sat_q8) >> 8)).clamp(0, 255) as usize;
                            dpx[0] = lut_b[bb];
                            dpx[1] = lut_g[gg];
                            dpx[2] = lut_r[rr];
                            dpx[3] = 255;
                        }
                    } else {
                        let src_mid = &src[inner_start * 4..inner_end * 4];
                        for (spx, dpx) in src_mid.chunks_exact(4).zip(dst_mid.chunks_exact_mut(4)) {
                            dpx[0] = lut_b[spx[0] as usize];
                            dpx[1] = lut_g[spx[1] as usize];
                            dpx[2] = lut_r[spx[2] as usize];
                            dpx[3] = 255;
                        }
                    }
                }

                // Rightmost pixel x = wu - 1
                if wu > 1 && wu - 1 >= start {
                    let si = (wu - 1) * 4;
                    let b = src[si] as i32;
                    let g = src[si + 1] as i32;
                    let r = src[si + 2] as i32;
                    let (rr, gg, bb) = if has_sat {
                        let luma = (r * 77 + g * 150 + b * 29) >> 8;
                        (
                            (luma + (((r - luma) * sat_q8) >> 8)).clamp(0, 255),
                            (luma + (((g - luma) * sat_q8) >> 8)).clamp(0, 255),
                            (luma + (((b - luma) * sat_q8) >> 8)).clamp(0, 255),
                        )
                    } else {
                        (r, g, b)
                    };
                    dst[si] = lut_b[bb as usize];
                    dst[si + 1] = lut_g[gg as usize];
                    dst[si + 2] = lut_r[rr as usize];
                    dst[si + 3] = 255;
                }
            }
        }
        VulkanShaderMode::HdrCinema => {
            // Single-pass merged HDR Cinema + CAS Sharpen + User Grading via L1 LUTs & >> 8 shifts!
            let total_sharp_q8 = 64 + sharp_q8;
            let sat_r_q8 = (1.24 * cfg.saturation * 256.0).round() as i32;
            let sat_g_q8 = (1.22 * cfg.saturation * 256.0).round() as i32;
            let sat_b_q8 = (1.26 * cfg.saturation * 256.0).round() as i32;

            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                if split_x > 0 {
                    dst[..split_x * 4].copy_from_slice(&src[..split_x * 4]);
                }
                let start = split_x;
                let inner_start = start.max(1);
                let inner_end = wu.saturating_sub(1);

                // Left border pixel x = 0
                if start == 0 && wu > 0 {
                    let b = src[0] as i32;
                    let g = src[1] as i32;
                    let r = src[2] as i32;
                    let luma = (r * 77 + g * 150 + b * 29) >> 8;
                    let rr = (luma + (((r - luma) * sat_r_q8) >> 8)).clamp(0, 255) as usize;
                    let gg = (luma + (((g - luma) * sat_g_q8) >> 8)).clamp(0, 255) as usize;
                    let bb = (luma + (((b - luma) * sat_b_q8) >> 8)).clamp(0, 255) as usize;
                    dst[0] = lut_b[bb];
                    dst[1] = lut_g[gg];
                    dst[2] = lut_r[rr];
                    dst[3] = 255;
                }

                // Interior SIMD-friendly slice loop (zero bounds checks, zero divisions!)
                if inner_start < inner_end {
                    let dst_mid = &mut dst[inner_start * 4..inner_end * 4];
                    let s_left = &src[(inner_start - 1) * 4..(inner_end - 1) * 4];
                    let s_cur = &src[inner_start * 4..inner_end * 4];
                    let s_right = &src[(inner_start + 1) * 4..(inner_end + 1) * 4];

                    for (((pl, pc), pr), dpx) in s_left
                        .chunks_exact(4)
                        .zip(s_cur.chunks_exact(4))
                        .zip(s_right.chunks_exact(4))
                        .zip(dst_mid.chunks_exact_mut(4))
                    {
                        let mut b = pc[0] as i32;
                        let mut g = pc[1] as i32;
                        let mut r = pc[2] as i32;

                        let lb = (pl[0] as i32 + pr[0] as i32) >> 1;
                        let lg = (pl[1] as i32 + pr[1] as i32) >> 1;
                        let lr = (pl[2] as i32 + pr[2] as i32) >> 1;

                        b += ((b - lb) * total_sharp_q8) >> 8;
                        g += ((g - lg) * total_sharp_q8) >> 8;
                        r += ((r - lr) * total_sharp_q8) >> 8;

                        let luma = (r * 77 + g * 150 + b * 29) >> 8;
                        let rr = (luma + (((r - luma) * sat_r_q8) >> 8)).clamp(0, 255) as usize;
                        let gg = (luma + (((g - luma) * sat_g_q8) >> 8)).clamp(0, 255) as usize;
                        let bb = (luma + (((b - luma) * sat_b_q8) >> 8)).clamp(0, 255) as usize;

                        dpx[0] = lut_b[bb];
                        dpx[1] = lut_g[gg];
                        dpx[2] = lut_r[rr];
                        dpx[3] = 255;
                    }
                }

                // Right border pixel x = wu - 1
                if wu > 1 && wu - 1 >= start {
                    let si = (wu - 1) * 4;
                    let b = src[si] as i32;
                    let g = src[si + 1] as i32;
                    let r = src[si + 2] as i32;
                    let luma = (r * 77 + g * 150 + b * 29) >> 8;
                    let rr = (luma + (((r - luma) * sat_r_q8) >> 8)).clamp(0, 255) as usize;
                    let gg = (luma + (((g - luma) * sat_g_q8) >> 8)).clamp(0, 255) as usize;
                    let bb = (luma + (((b - luma) * sat_b_q8) >> 8)).clamp(0, 255) as usize;
                    dst[si] = lut_b[bb];
                    dst[si + 1] = lut_g[gg];
                    dst[si + 2] = lut_r[rr];
                    dst[si + 3] = 255;
                }
            }
        }
        VulkanShaderMode::CyberCrt => {
            let shift = 3usize;
            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                if split_x > 0 {
                    dst[..split_x * 4].copy_from_slice(&src[..split_x * 4]);
                }
                let (lr, lg, lb) = if (y & 1) == 1 {
                    (lut_r_scan, lut_g_scan, lut_b_scan)
                } else {
                    (lut_r, lut_g, lut_b)
                };

                for x in split_x..wu {
                    let si = x * 4;
                    let rx = (x + shift).min(wu - 1) * 4;
                    let bx = x.saturating_sub(shift) * 4;
                    if !has_sat {
                        dst[si] = lb[src[bx] as usize];
                        dst[si + 1] = lg[src[si + 1] as usize];
                        dst[si + 2] = lr[src[rx + 2] as usize];
                        dst[si + 3] = 255;
                    } else {
                        let b = lb[src[bx] as usize] as i32;
                        let g = lg[src[si + 1] as usize] as i32;
                        let r = lr[src[rx + 2] as usize] as i32;
                        let luma = (r * 77 + g * 150 + b * 29) >> 8;
                        dst[si] = (luma + (((b - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
                        dst[si + 1] = (luma + (((g - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
                        dst[si + 2] = (luma + (((r - luma) * sat_q8) >> 8)).clamp(0, 255) as u8;
                        dst[si + 3] = 255;
                    }
                }
            }
        }
        VulkanShaderMode::ThermalVision => {
            // 100% LUT-driven FLIR thermal map: 1 luma shift + 1 table lookup per pixel!
            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                if split_x > 0 {
                    dst[..split_x * 4].copy_from_slice(&src[..split_x * 4]);
                }
                let src_slice = &src[split_x * 4..];
                let dst_slice = &mut dst[split_x * 4..];
                for (spx, dpx) in src_slice.chunks_exact(4).zip(dst_slice.chunks_exact_mut(4)) {
                    let luma = ((spx[2] as usize * 77 + spx[1] as usize * 150 + spx[0] as usize * 29) >> 8) & 0xFF;
                    dpx.copy_from_slice(&thermal_lut[luma]);
                }
            }
        }
        VulkanShaderMode::NeonEdge => {
            let (ar, ag, ab) = (
                cfg.accent_u8.0 as i32,
                cfg.accent_u8.1 as i32,
                cfg.accent_u8.2 as i32,
            );
            let edge_boost = 3 + ((sharp_q8 >> 6).min(4));

            for (local_y, y) in (y_start..y_end).enumerate() {
                let src = &raw_bgra[y * in_stride..y * in_stride + out_stride];
                let y_dn = (y + 1).min(hu - 1);
                let src_dn = &raw_bgra[y_dn * in_stride..y_dn * in_stride + out_stride];
                let dst = &mut band_dst[local_y * out_stride..(local_y + 1) * out_stride];
                if split_x > 0 {
                    dst[..split_x * 4].copy_from_slice(&src[..split_x * 4]);
                }

                let inner_end = wu.saturating_sub(1);
                if split_x < inner_end {
                    let s_cur = &src[split_x * 4..inner_end * 4];
                    let s_right = &src[(split_x + 1) * 4..(inner_end + 1) * 4];
                    let s_dn = &src_dn[split_x * 4..inner_end * 4];
                    let dst_mid = &mut dst[split_x * 4..inner_end * 4];

                    for (((pc, pr), pd), dpx) in s_cur
                        .chunks_exact(4)
                        .zip(s_right.chunks_exact(4))
                        .zip(s_dn.chunks_exact(4))
                        .zip(dst_mid.chunks_exact_mut(4))
                    {
                        let l0 = (pc[2] as i32 * 77 + pc[1] as i32 * 150 + pc[0] as i32 * 29) >> 8;
                        let lx = (pr[2] as i32 * 77 + pr[1] as i32 * 150 + pr[0] as i32 * 29) >> 8;
                        let ly = (pd[2] as i32 * 77 + pd[1] as i32 * 150 + pd[0] as i32 * 29) >> 8;

                        let e = (((l0 - lx).abs() + (l0 - ly).abs()) * edge_boost).clamp(0, 255);
                        let base = (l0 * 43) >> 8; // fast l0 / 6 with zero division

                        let mut r = (base + ((ar * e) >> 8)).clamp(0, 255);
                        let mut g = (base + ((ag * e) >> 8)).clamp(0, 255);
                        let mut b = (base + 12 + ((ab * e) >> 8)).clamp(0, 255);

                        if has_sat {
                            let yl = (r * 77 + g * 150 + b * 29) >> 8;
                            r = (yl + (((r - yl) * sat_q8) >> 8)).clamp(0, 255);
                            g = (yl + (((g - yl) * sat_q8) >> 8)).clamp(0, 255);
                            b = (yl + (((b - yl) * sat_q8) >> 8)).clamp(0, 255);
                        }
                        if has_grade_tone {
                            dpx[0] = lut_b[b as usize];
                            dpx[1] = lut_g[g as usize];
                            dpx[2] = lut_r[r as usize];
                        } else {
                            dpx[0] = b as u8;
                            dpx[1] = g as u8;
                            dpx[2] = r as u8;
                        }
                        dpx[3] = 255;
                    }
                }

                // Rightmost pixel x = wu - 1
                if wu > 0 && wu - 1 >= split_x {
                    let si = (wu - 1) * 4;
                    let l0 = (src[si + 2] as i32 * 77 + src[si + 1] as i32 * 150 + src[si] as i32 * 29) >> 8;
                    let ly = (src_dn[si + 2] as i32 * 77 + src_dn[si + 1] as i32 * 150 + src_dn[si] as i32 * 29) >> 8;
                    let e = ((l0 - ly).abs() * edge_boost).clamp(0, 255);
                    let base = (l0 * 43) >> 8;
                    let mut r = (base + ((ar * e) >> 8)).clamp(0, 255);
                    let mut g = (base + ((ag * e) >> 8)).clamp(0, 255);
                    let mut b = (base + 12 + ((ab * e) >> 8)).clamp(0, 255);
                    if has_sat {
                        let yl = (r * 77 + g * 150 + b * 29) >> 8;
                        r = (yl + (((r - yl) * sat_q8) >> 8)).clamp(0, 255);
                        g = (yl + (((g - yl) * sat_q8) >> 8)).clamp(0, 255);
                        b = (yl + (((b - yl) * sat_q8) >> 8)).clamp(0, 255);
                    }
                    let (ru, gu, bu) = (r as usize, g as usize, b as usize);
                    dst[si] = if has_grade_tone { lut_b[bu] } else { bu as u8 };
                    dst[si + 1] = if has_grade_tone { lut_g[gu] } else { gu as u8 };
                    dst[si + 2] = if has_grade_tone { lut_r[ru] } else { ru as u8 };
                    dst[si + 3] = 255;
                }
            }
        }
    }
}

/// Runs the selected real-time video pixel shader + optional Split-Screen Compare +
/// live Studio Deck Color Grading across multiple CPU cores with L1-cache LUTs,
/// then extracts 4-edge Ambilight colors and 32-bin RGB/Luma + 32×32 Vectorscope
/// from the processed output frame.
/// Returns `None` if frame dimensions or stride/buffer length are malformed.
pub fn process_video_frame(
    w: i32,
    h: i32,
    in_stride: usize,
    raw_bgra: &[u8],
    cfg: ShaderConfig,
) -> Option<ProcessedFrame> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let t0 = Instant::now();
    let wu = w as usize;
    let hu = h as usize;
    let out_stride = wu.checked_mul(4)?;
    let out_len = out_stride.checked_mul(hu)?;
    if in_stride < out_stride {
        return None;
    }
    let required_in = (hu - 1).checked_mul(in_stride)?.checked_add(out_stride)?;
    if raw_bgra.len() < required_in || out_stride > i32::MAX as usize {
        return None;
    }

    let mut out = PooledBgra::take(out_len);

    let split_x = if cfg.split_enabled {
        (((wu as f32) * cfg.split_ratio.clamp(0.02, 0.98)) as usize).min(wu)
    } else {
        0
    };

    // 1. Precompute L1-Cache Tone / Palette LUTs (once per frame, ~0.002ms)
    let (lut_r, lut_g, lut_b, lut_r_scan, lut_g_scan, lut_b_scan) = match cfg.mode {
        VulkanShaderMode::HdrCinema => {
            let lr = build_tone_lut(1.14, 130.0, cfg.contrast, cfg.brightness);
            let lg = build_tone_lut(1.12, 128.0, cfg.contrast, cfg.brightness);
            let lb = build_tone_lut(1.16, 128.0, cfg.contrast, cfg.brightness);
            (lr, lg, lb, lr, lg, lb)
        }
        VulkanShaderMode::CyberCrt => (
            build_linear_lut(1.18, cfg.contrast, cfg.brightness),
            build_linear_lut(1.04, cfg.contrast, cfg.brightness),
            build_linear_lut(1.26, cfg.contrast, cfg.brightness),
            build_linear_lut(1.18 * 0.70, cfg.contrast, cfg.brightness),
            build_linear_lut(1.04 * 0.70, cfg.contrast, cfg.brightness),
            build_linear_lut(1.26 * 0.76, cfg.contrast, cfg.brightness),
        ),
        _ => {
            let l = build_tone_lut(1.0, 128.0, cfg.contrast, cfg.brightness);
            (l, l, l, l, l, l)
        }
    };
    let thermal_lut = if cfg.mode == VulkanShaderMode::ThermalVision {
        build_thermal_lut(&cfg)
    } else {
        [[0u8; 4]; 256]
    };

    // 2. Execute Parallel Multi-Core Row-Striped Shader Pass (band 0 runs on current thread)
    let fast_bypass = cfg.mode == VulkanShaderMode::PureBypass && !cfg.has_grading();
    if fast_bypass && in_stride == out_stride {
        out.copy_from_slice(&raw_bgra[..out_len]);
    } else {
        let n_threads = if hu >= 128 {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(1, 8)
        } else {
            1
        };

        if n_threads <= 1 {
            process_row_band(
                0,
                hu,
                wu,
                hu,
                in_stride,
                out_stride,
                raw_bgra,
                &mut out,
                split_x,
                &cfg,
                &lut_r,
                &lut_g,
                &lut_b,
                &lut_r_scan,
                &lut_g_scan,
                &lut_b_scan,
                &thermal_lut,
            );
        } else {
            let rows_per_band = hu.div_ceil(n_threads);
            let bytes_per_band = rows_per_band * out_stride;
            let cfg_ref = &cfg;
            let lr = &lut_r;
            let lg = &lut_g;
            let lb = &lut_b;
            let lrs = &lut_r_scan;
            let lgs = &lut_g_scan;
            let lbs = &lut_b_scan;
            let tlut = &thermal_lut;

            std::thread::scope(|scope| {
                let mut bands = out.chunks_mut(bytes_per_band).enumerate();
                let first_band = bands.next();
                for (band_idx, band_dst) in bands {
                    let y_start = band_idx * rows_per_band;
                    let y_end = (y_start + rows_per_band).min(hu);
                    scope.spawn(move || {
                        process_row_band(
                            y_start,
                            y_end,
                            wu,
                            hu,
                            in_stride,
                            out_stride,
                            raw_bgra,
                            band_dst,
                            split_x,
                            cfg_ref,
                            lr,
                            lg,
                            lb,
                            lrs,
                            lgs,
                            lbs,
                            tlut,
                        );
                    });
                }
                if let Some((band_idx, band_dst)) = first_band {
                    let y_start = band_idx * rows_per_band;
                    let y_end = (y_start + rows_per_band).min(hu);
                    process_row_band(
                        y_start,
                        y_end,
                        wu,
                        hu,
                        in_stride,
                        out_stride,
                        raw_bgra,
                        band_dst,
                        split_x,
                        cfg_ref,
                        lr,
                        lg,
                        lb,
                        lrs,
                        lgs,
                        lbs,
                        tlut,
                    );
                }
            });
        }
    }

    // 3. Sparse 4×4 pass on processed output (cache-hot): Ambilight + RGB/Luma + Vectorscope
    let mut top_acc = EdgeAcc::default();
    let mut bot_acc = EdgeAcc::default();
    let mut left_acc = EdgeAcc::default();
    let mut right_acc = EdgeAcc::default();

    let mut r_cnt = [0u32; 32];
    let mut g_cnt = [0u32; 32];
    let mut b_cnt = [0u32; 32];
    let mut l_cnt = [0u32; 32];
    let mut vec_cnt = [[0u32; 32]; 32];

    let edge_y = (hu / 8).max(4);
    let edge_x = (wu / 8).max(4);

    for y in (0..hu).step_by(4) {
        let row = &out[y * out_stride..(y + 1) * out_stride];
        let in_top = y < edge_y;
        let in_bot = y >= hu.saturating_sub(edge_y);

        for (step_idx, px16) in row.chunks_exact(16).enumerate() {
            let x = step_idx * 4;
            let b = px16[0] as i32;
            let g = px16[1] as i32;
            let r = px16[2] as i32;

            r_cnt[(r as usize) >> 3] += 1;
            g_cnt[(g as usize) >> 3] += 1;
            b_cnt[(b as usize) >> 3] += 1;
            let luma = ((r * 77 + g * 150 + b * 29) >> 8).clamp(0, 255) as usize;
            l_cnt[luma >> 3] += 1;

            let cb = ((32768 - 43 * r - 85 * g + 128 * b) >> 8).clamp(0, 255) as usize;
            let cr = ((32768 + 128 * r - 107 * g - 21 * b) >> 8).clamp(0, 255) as usize;
            vec_cnt[cr >> 3][cb >> 3] += 1;

            if in_top {
                top_acc.add(r, g, b);
            }
            if in_bot {
                bot_acc.add(r, g, b);
            }
            if x < edge_x {
                left_acc.add(r, g, b);
            } else if x >= wu.saturating_sub(edge_x) {
                right_acc.add(r, g, b);
            }
        }
    }

    let norm_bins = |counts: &[u32; 32]| -> [f32; 32] {
        let max_v = (*counts.iter().max().unwrap_or(&1)).max(1) as f32;
        let mut out_b = [0.0f32; 32];
        for i in 0..32 {
            out_b[i] = (counts[i] as f32 / max_v).sqrt();
        }
        out_b
    };

    let mut vec_max = 1u32;
    for row in &vec_cnt {
        for &v in row {
            if v > vec_max {
                vec_max = v;
            }
        }
    }
    let vec_max_f = vec_max as f32;
    let mut vector_bins = [[0u8; 32]; 32];
    for r in 0..32 {
        for c in 0..32 {
            let v = vec_cnt[r][c];
            if v > 0 {
                vector_bins[r][c] = ((v as f32 / vec_max_f).sqrt() * 255.0).round() as u8;
            }
        }
    }

    let shader_ms = t0.elapsed().as_secs_f32() * 1000.0;

    Some(ProcessedFrame {
        width: w,
        height: h,
        stride: out_stride as i32,
        bgra: out,
        ambilight: AmbilightEdges {
            top: top_acc.avg_vibrant(),
            bottom: bot_acc.avg_vibrant(),
            left: left_acc.avg_vibrant(),
            right: right_acc.avg_vibrant(),
        },
        r_bins: norm_bins(&r_cnt),
        g_bins: norm_bins(&g_cnt),
        b_bins: norm_bins(&b_cnt),
        luma_bins: norm_bins(&l_cnt),
        vector_bins,
        shader_ms,
    })
}

#[cfg(test)]
mod bench {
    use super::*;

    #[test]
    fn bench_shaders_realtime() {
        for (label, w, h) in [("1024x576", 1024, 576), ("1920x1080", 1920, 1080)] {
            let stride = (w as usize) * 4;
            let raw: Vec<u8> = (0..stride * (h as usize))
                .map(|i| ((i.wrapping_mul(37)) & 0xFF) as u8)
                .collect();
            for mode in [
                VulkanShaderMode::HdrCinema,
                VulkanShaderMode::CyberCrt,
                VulkanShaderMode::ThermalVision,
                VulkanShaderMode::NeonEdge,
                VulkanShaderMode::PureBypass,
            ] {
                let cfg = ShaderConfig {
                    mode,
                    brightness: 0.14,
                    contrast: 1.25,
                    saturation: 1.35,
                    sharpen: 2.0,
                    ..Default::default()
                };
                // Warm up
                let _ = process_video_frame(w, h, stride, &raw, cfg);
                let mut sum = 0.0f32;
                let runs = 20;
                for _ in 0..runs {
                    let pf = process_video_frame(w, h, stride, &raw, cfg).expect("valid frame");
                    sum += pf.shader_ms;
                }
                println!(
                    "BENCH {label} | {:10} + Full Grading -> {:.2} ms/frame",
                    mode.label(),
                    sum / runs as f32
                );
            }
        }
    }

    #[test]
    fn rejects_malformed_strides_and_buffers_without_panic() {
        let cfg = ShaderConfig::default();
        assert!(process_video_frame(0, 10, 0, &[], cfg).is_none());
        assert!(process_video_frame(16, 16, 32, &[0u8; 2048], cfg).is_none());
        assert!(process_video_frame(16, 16, 64, &[0u8; 100], cfg).is_none());
    }

    #[test]
    fn telemetry_reflects_processed_output_and_rightmost_neon_edge() {
        let w = 16;
        let h = 16;
        let stride = (w as usize) * 4;
        // Pure red BGRA frame
        let mut raw = vec![0u8; stride * (h as usize)];
        for px in raw.chunks_exact_mut(4) {
            px[0] = 0;   // B
            px[1] = 0;   // G
            px[2] = 255; // R
            px[3] = 255; // A
        }
        let bw_cfg = ShaderConfig {
            mode: VulkanShaderMode::PureBypass,
            saturation: 0.0,
            ..Default::default()
        };
        let pf = process_video_frame(w, h, stride, &raw, bw_cfg).expect("valid");
        let (r, g, b) = pf.ambilight.top;
        assert!((r - g).abs() < 0.02 && (g - b).abs() < 0.02, "expected neutral gray, got ({r}, {g}, {b})");

        let neon_bw = ShaderConfig {
            mode: VulkanShaderMode::NeonEdge,
            accent_u8: (255, 0, 0),
            saturation: 0.0,
            ..Default::default()
        };
        let pf_neon = process_video_frame(w, h, stride, &raw, neon_bw).expect("valid");
        let last = ((w - 1) as usize) * 4;
        assert_eq!(pf_neon.bgra[last], pf_neon.bgra[last + 1]);
        assert_eq!(pf_neon.bgra[last + 1], pf_neon.bgra[last + 2]);
    }
}
