use std::f64::consts::{SQRT_2, TAU};

/// Minimum standard deviation floor to prevent division by zero on single-node clusters.
pub const MIN_SD: f64 = 1e-4;

/// Maximum theoretical standard deviation on a unit-length periodic axis $[0, 1)$.
/// Used to normalize $\sigma$ into $[0.0, 1.0]$ for fixed-point bit quantization.
pub const MAX_TOROIDAL_SD: f64 = 0.5;

/// A deterministic coordinate on the repeating 2D unit plane $[0.0, 1.0) \times [0.0, 1.0)$.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

impl Point2D {
    /// Creates a new `Point2D`, wrapping coordinates into $[0.0, 1.0)$.
    #[inline]
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            x: x.rem_euclid(1.0),
            y: y.rem_euclid(1.0),
        }
    }

    /// Deterministically maps a 64-bit node identifier onto the repeating 2D plane.
    ///
    /// Uses a SplitMix64 finalizer so sequential `NodeId`s (e.g., `1, 2, 3`) spread
    /// uniformly across the 2D torus rather than clustering near `(0, 0)`.
    pub fn from_u64(id: u64) -> Self {
        let mut z = id.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let h = z ^ (z >> 31);

        let x_bits = (h >> 32) as u32;
        let y_bits = (h & 0xFFFF_FFFF) as u32;

        Self {
            x: (x_bits as f64) / (u32::MAX as f64 + 1.0),
            y: (y_bits as f64) / (u32::MAX as f64 + 1.0),
        }
    }
}

/// Shortest signed displacement from `center` to `val` on a repeating $[0.0, 1.0)$ axis.
///
/// Re-centers the periodic axis on `center`, returning a value in $[-0.5, 0.5)$.
#[inline]
pub fn wrapped_diff(val: f64, center: f64) -> f64 {
    (val - center + 0.5).rem_euclid(1.0) - 0.5
}

/// Fast Abramowitz & Stegun approximation of the Gauss error function $\text{erf}(x)$
/// (maximum error $< 1.5 \times 10^{-7}$).
#[inline]
fn erf_approx(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let poly = t
        * (0.254829592
            + t * (-0.284496736
                + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    sign * (1.0 - poly * (-x * x).exp())
}

/// A 2D statistical distribution on the repeating unit torus $[0, 1)^2$.
///
/// Represents both topological meeting spots (`ConfluId`) and pub/sub subscriber
/// communities (`CliqueId`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToroidalDist2D {
    /// Circular center $(\mu_x, \mu_y) \in [0.0, 1.0)^2$.
    pub mean: (f64, f64),
    /// Re-centered Euclidean standard deviation $(\sigma_x, \sigma_y) \in [\text{MIN\_SD}, 0.5]$.
    pub sd: (f64, f64),
}

impl ToroidalDist2D {
    /// Constructs a `ToroidalDist2D` directly from precomputed mean and standard deviation.
    pub fn new(mean: (f64, f64), sd: (f64, f64)) -> Self {
        Self {
            mean: (mean.0.rem_euclid(1.0), mean.1.rem_euclid(1.0)),
            sd: (
                sd.0.clamp(MIN_SD, MAX_TOROIDAL_SD),
                sd.1.clamp(MIN_SD, MAX_TOROIDAL_SD),
            ),
        }
    }

    /// Computes the repeating-plane center and re-centered Euclidean SD from a slice of points.
    ///
    /// # Algorithm
    /// 1. Converts each coordinate $u \in [0, 1)$ into an angle $\theta = 2\pi u$ on the
    ///    unit circle and averages $(\cos\theta, \sin\theta)$ to find the wrap-around mean.
    /// 2. If antipodal points cancel near the origin ($R < 10^{-9}$), falls back to
    ///    `anchor` (typically the local node's own `Point2D`) or the first point in the slice.
    /// 3. Re-centers the unit tile on $(\mu_x, \mu_y)$ and computes flat 2D Euclidean SD.
    pub fn from_points(points: &[Point2D], anchor: Option<Point2D>) -> Option<Self> {
        if points.is_empty() {
            return None;
        }

        let n = points.len() as f64;
        let fallback = anchor.unwrap_or(points[0]);

        let circular_mean = |extract: fn(&Point2D) -> f64, fb: f64| -> f64 {
            let mut sum_cos = 0.0;
            let mut sum_sin = 0.0;
            for p in points {
                let theta = extract(p).rem_euclid(1.0) * TAU;
                sum_cos += theta.cos();
                sum_sin += theta.sin();
            }
            let avg_cos = sum_cos / n;
            let avg_sin = sum_sin / n;
            let r = avg_cos.hypot(avg_sin);

            if r < 1e-9 {
                fb.rem_euclid(1.0)
            } else {
                // Blend fallback proportionally to (1 - r) to stabilize near-antipodal sets
                let fb_theta = fb.rem_euclid(1.0) * TAU;
                let w_fb = (1.0 - r).powi(4);
                let blended_cos = avg_cos + w_fb * fb_theta.cos();
                let blended_sin = avg_sin + w_fb * fb_theta.sin();
                (blended_sin.atan2(blended_cos) / TAU).rem_euclid(1.0)
            }
        };

        let mx = circular_mean(|p| p.x, fallback.x);
        let my = circular_mean(|p| p.y, fallback.y);

        // Re-center the unit tile on (mx, my) and compute standard 2D Euclidean SD
        let mut var_x = 0.0;
        let mut var_y = 0.0;
        for p in points {
            let dx = wrapped_diff(p.x, mx);
            let dy = wrapped_diff(p.y, my);
            var_x += dx * dx;
            var_y += dy * dy;
        }

        let sx = (var_x / n).sqrt().clamp(MIN_SD, MAX_TOROIDAL_SD);
        let sy = (var_y / n).sqrt().clamp(MIN_SD, MAX_TOROIDAL_SD);

        Some(Self {
            mean: (mx, my),
            sd: (sx, sy),
        })
    }

    /// Evaluates the normalized 2D Gaussian height in $[0.0, 1.0]$ at `pt`.
    ///
    /// Returns `1.0` when `pt == self.mean`, decaying smoothly with Mahalanobis distance.
    pub fn point_height(&self, pt: Point2D) -> f64 {
        let sx = self.sd.0.max(MIN_SD);
        let sy = self.sd.1.max(MIN_SD);
        let zx = wrapped_diff(pt.x, self.mean.0) / sx;
        let zy = wrapped_diff(pt.y, self.mean.1) / sy;
        (-0.5 * (zx * zx + zy * zy)).exp()
    }

    /// Computes the directional likelihood in $[0.0, 1.0]$ that `sample` ($B$)
    /// is a representative sample drawn from population `self` ($A$), without needing $n$.
    ///
    /// Uses normalized Kullback-Leibler divergence:
    /// $$L(B \mid A) = \exp\big(-D_{\text{KL}}(B \,\|\, A)\big)$$
    pub fn sample_likelihood(&self, sample: &ToroidalDist2D) -> f64 {
        let axis_kl = |ma: f64, sa: f64, mb: f64, sb: f64| -> f64 {
            let sa = sa.max(MIN_SD);
            let sb = sb.max(MIN_SD);
            let dx = wrapped_diff(mb, ma);
            let va = sa * sa;
            let vb = sb * sb;
            ((sa / sb).ln() + (vb + dx * dx) / (2.0 * va) - 0.5).max(0.0)
        };

        let total_kl = axis_kl(self.mean.0, self.sd.0, sample.mean.0, sample.sd.0)
            + axis_kl(self.mean.1, self.sd.1, sample.mean.1, sample.sd.1);

        (-total_kl).exp()
    }

    /// Computes the symmetric 2D Bhattacharyya similarity coefficient in $[0.0, 1.0]$
    /// between `self` and `other`.
    pub fn similarity(&self, other: &ToroidalDist2D) -> f64 {
        let axis_bc = |ma: f64, sa: f64, mb: f64, sb: f64| -> f64 {
            let sa = sa.max(MIN_SD);
            let sb = sb.max(MIN_SD);
            let va = sa * sa;
            let vb = sb * sb;
            let v_sum = va + vb;
            let dx = wrapped_diff(ma, mb);

            let spread_term = ((2.0 * sa * sb) / v_sum).sqrt();
            let center_term = (-(dx * dx) / (4.0 * v_sum)).exp();
            spread_term * center_term
        };

        axis_bc(self.mean.0, self.sd.0, other.mean.0, other.sd.0)
            * axis_bc(self.mean.1, self.sd.1, other.mean.1, other.sd.1)
    }

    /// Estimates the probability in $(0.0, 1.0]$ that a random member of population `self`
    /// falls inside the footprint of `sample` (accounting for both spread coverage and
    /// center offset).
    pub fn member_capture_probability(&self, sample: &ToroidalDist2D) -> f64 {
        const WINDOW_SIGMA: f64 = 1.75;

        let axis_cover = |s_pop: f64, s_samp: f64| -> f64 {
            let s_pop = s_pop.max(MIN_SD);
            let s_samp = s_samp.max(MIN_SD);
            let z = (WINDOW_SIGMA * s_samp) / (SQRT_2 * s_pop);
            erf_approx(z).clamp(0.05, 1.0)
        };

        let spread_cover =
            axis_cover(self.sd.0, sample.sd.0) * axis_cover(self.sd.1, sample.sd.1);

        // Discount coverage if the sample's center is offset from the population center
        let sx = self.sd.0.max(MIN_SD);
        let sy = self.sd.1.max(MIN_SD);
        let zx = wrapped_diff(sample.mean.0, self.mean.0) / sx;
        let zy = wrapped_diff(sample.mean.1, self.mean.1) / sy;
        let center_align = (-0.5 * (zx * zx + zy * zy)).exp();

        (spread_cover * center_align).clamp(1e-4, 1.0)
    }

    /// Merges a newly observed `sample` of `k` members into `self`, decaying the prior
    /// distribution in proportion to `k / (k + memory_cap)` using exact toroidal mixture variance.
    pub fn merge_sample(&mut self, sample: &ToroidalDist2D, k: usize, memory_cap: f64) {
        if k == 0 {
            return;
        }

        let k_f = k as f64;
        let alpha = k_f / (k_f + memory_cap.max(1.0));
        let keep = 1.0 - alpha;

        let merge_axis = |old_m: f64, old_s: f64, new_m: f64, new_s: f64| -> (f64, f64) {
            let old_s = old_s.max(MIN_SD);
            let new_s = new_s.max(MIN_SD);

            let d_mu = wrapped_diff(new_m, old_m);
            let updated_m = (old_m + alpha * d_mu).rem_euclid(1.0);

            let updated_var = keep * (old_s * old_s)
                + alpha * (new_s * new_s)
                + alpha * keep * (d_mu * d_mu);

            (
                updated_m,
                updated_var.sqrt().clamp(MIN_SD, MAX_TOROIDAL_SD),
            )
        };
let (mx, sx) = merge_axis(self.mean.0, self.sd.0, sample.mean.0, sample.sd.0);
let (my, sy) = merge_axis(self.mean.1, self.sd.1, sample.mean.1, sample.sd.1);
self.mean = (mx, my);
self.sd = (sx, sy);
}
}
