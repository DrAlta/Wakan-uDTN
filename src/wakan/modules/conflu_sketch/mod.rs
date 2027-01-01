//! SetSketch register-based Conflu identifier ([`SetSketchId`] & [`TruncatedSetSketchId`])
//! with Newton-Raphson cardinality estimation, inclusion-exclusion containment, and
//! standard-deviation (SD) membership testing.

use std::hash::Hash;

use crate::wakan::modules::conflu::{ConfluId, PrecisionTier, TruncatedConfluKey};

/// Number of 8-bit registers in a full [`ConfluSketch`] (16 bytes total).
pub const SET_SKETCH_M: usize = 16;

/// Logarithmic register base $b$ (smaller $b$ gives finer resolution per register).
const BASE_B: f64 = 1.12;

/// Exponential rate parameter $a$.
const RATE_A: f64 = 1.0;

/// Number of standard deviations above the null collision mean required to classify
/// a candidate node as `Some(true)` in [`ConfluSketch::contains_node`].
const MEMBERSHIP_SD_SIGMA: f64 = 2.0;

/// SplitMix64 mixing function for deterministic, uncorrelated per-register uniform draws.
#[inline]
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Maps a 64-bit hash to a strict open-interval uniform float $U \in (0, 1)$.
#[inline]
fn u64_to_unit_open(h: u64) -> f64 {
    ((h >> 11) as f64 + 0.5) / ((1u64 << 53) as f64)
}

/// Register index convention (standard Ertl SetSketch):
/// - `0` = empty register ($Y_j > a$)
/// - `k >= 1` means $a \cdot b^{-k} < Y_j \le a \cdot b^{1 - k}$
#[inline]
fn register_value_for_hash(h: u64) -> u8 {
    let u = u64_to_unit_open(h);
    let y = -u.ln() / RATE_A;
    // Standard Ertl floor: k = floor(1 - log_b(y / a)), clamped to 1..=255
    let raw = (1.0 - (y / RATE_A).ln() / BASE_B.ln()).floor();
    raw.clamp(1.0, 255.0) as u8
}

/// Returns how many leading registers are active for a given LoRa [`PrecisionTier`].
#[inline]
const fn active_registers_for_tier(tier: PrecisionTier) -> usize {
    match tier {
        PrecisionTier::Bits64 => 8, // 8 bytes
        PrecisionTier::Bits48 => 6, // 6 bytes
        PrecisionTier::Bits32 => 4, // 4 bytes
        PrecisionTier::Bits16 => 2, // 2 bytes
    }
}

/// Estimates cardinality $\hat{n}$ over `regs[..len]` via Newton-Raphson on Ertl's
/// SetSketch survival equation $\sum_{j=0}^{m-1} \exp(-n \cdot a \cdot b^{-K_j}) = m_0$.
fn estimate_cardinality_slice(regs: &[u8]) -> f64 {
    let m = regs.len();
    if m == 0 || regs.iter().all(|&r| r == 0) {
        return 0.0;
    }

    let mut zero_count = 0usize;
    let mut rates = Vec::with_capacity(m);
    for &k in regs {
        if k == 0 {
            zero_count += 1;
        } else {
            // Upper threshold of register k: t_k = a * b^(1 - k)
            let rate = RATE_A * BASE_B.powi(1 - (k as i32));
            rates.push(rate);
        }
    }

    // Initial guess from sum of inverse thresholds
    let sum_rates: f64 = rates.iter().sum();
    let mut n = if sum_rates > 0.0 {
        ((m - zero_count) as f64 / sum_rates).max(1.0)
    } else {
        1.0
    };

    // Newton-Raphson solver for:
    //   g(n) = zero_count + sum_{k >= 1} exp(-n * rate_k) - m * (1 - 1/b) ...
    // Using exact register probability P(K_j == k) = exp(-n * a * b^(1-k)) - exp(-n * a * b^(-k)):
    // Maximize log-likelihood L(n) = zero_count * (-n * a) + sum_{k >= 1} ln(exp(-n*t_hi) - exp(-n*t_lo))
    let inv_b = 1.0 / BASE_B;
    for _ in 0..12 {
        let mut grad = -(zero_count as f64) * RATE_A;
        let mut hess = 0.0;

        for &t_hi in &rates {
            let t_lo = t_hi * inv_b;
            let delta = (t_hi - t_lo) * n;
            // exp(-n*t_lo) - exp(-n*t_hi) = exp(-n*t_lo) * (1 - exp(-delta))
            let exp_neg_delta = (-delta).exp();
            let one_minus = (1.0 - exp_neg_delta).max(1e-15);

            // d/dn ln(...) = -t_lo + (t_hi - t_lo) * exp(-delta) / (1 - exp(-delta))
            let ratio = exp_neg_delta / one_minus;
            let d1 = -t_lo + (t_hi - t_lo) * ratio;
            let d2 = -((t_hi - t_lo).powi(2)) * ratio / one_minus;

            grad += d1;
            hess += d2;
        }

        if hess.abs() < 1e-15 {
            break;
        }
        let step = grad / hess;
        n = (n - step).max(0.5);
        if step.abs() < 1e-4 {
            break;
        }
    }

    n.max(1.0)
}

/// Standard-deviation (SD) membership test for candidate `node_id` against `regs`:
/// 1. Monotonicity check: if any $K_j(x) > K_j(S)$, returns `Some(false)` (definitely absent).
/// 2. Null collision check: computes the exact survival probability
///    $P_{\text{pass}} = \prod_j \exp(-a b^{-K_j(S)})$ that a random non-member stays $\le K_j(S)$
///    across all registers, together with the tie-count z-score $(T - \mu_0) / \sigma_0$.
///    - If $P_{\text{pass}} < 0.01$ or $z \ge \text{MEMBERSHIP\_SD\_SIGMA}$, returns `Some(true)`.
///    - Otherwise (high-cardinality sketch where non-members pass by chance), returns `None`.
fn sd_membership_test(regs: &[u8], node_id: u64) -> Option<bool> {
    let m = regs.len();
    if m == 0 || regs.iter().all(|&r| r == 0) {
        return Some(false);
    }

    let inv_b = 1.0 / BASE_B;
    let mut ties = 0.0;
    let mut null_tie_mean = 0.0;
    let mut null_tie_var = 0.0;
    let mut log_p_pass = 0.0;

    for (j, &k_s) in regs.iter().enumerate() {
        let h = mix64(node_id ^ ((j as u64).wrapping_mul(0x517C_C1B7_2722_0A95)));
        let k_x = register_value_for_hash(h);

        // 1. Strict monotonicity filter: definite non-member
        if k_x > k_s {
            return Some(false);
        }

        if k_s == 0 {
            continue;
        }

        // Upper and lower exponential thresholds for register k_s:
        // K_j(x) <= k_s  <=>  Y_j(x) > a * b^(-k_s) = t_lo
        let t_hi = RATE_A * BASE_B.powi(1 - (k_s as i32));
        let t_lo = t_hi * inv_b;

        // Exact log-probability that a non-member has K_j(x) <= k_s
        log_p_pass -= t_lo;

        // Exact probability that a non-member ties K_j(x) == k_s
        let p_tie = ((-t_lo).exp() - (-t_hi).exp()).clamp(1e-12, 1.0 - 1e-12);
        if k_x == k_s {
            ties += 1.0;
        }
        null_tie_mean += p_tie;
        null_tie_var += p_tie * (1.0 - p_tie);
    }

    let null_sd = null_tie_var.sqrt().max(1e-6);
    let z_ties = (ties - null_tie_mean) / null_sd;
    let p_pass = log_p_pass.exp();

    if p_pass < 0.01 || z_ties >= MEMBERSHIP_SD_SIGMA {
        Some(true)
    } else {
        None
    }
}

/// Estimates directed containment $C(A \subseteq B) \in [0.0, 1.0]$ directly from
/// register dominance ($K_j(A) > K_j(B)$) and 1D monotone bisection over $n_{A \setminus B}$.
///
/// - Whenever $A \subseteq B$, $K_j(A) \le K_j(B)$ holds for all $j$, yielding exact `1.0`.
/// - Whenever $|V| > 0$ registers exceed $B$, solves $\sum_j (1 - \exp(-n_{\text{diff}} \cdot a b^{-K_j(B)})) = |V|$
///   via bisection to obtain $\hat{n}_{A \setminus B}$ without inclusion-exclusion cancellation.
fn estimate_directed_containment(a: &[u8], b: &[u8]) -> f64 {
    let m = a.len().min(b.len());
    if m == 0 || a[..m].iter().all(|&r| r == 0) {
        return 0.0;
    }
    if b[..m].iter().all(|&r| r == 0) {
        return 0.0;
    }

    let inv_b = 1.0 / BASE_B;
    let mut violations = 0usize;
    let mut thresholds = Vec::with_capacity(m);

    for i in 0..m {
        if a[i] > b[i] {
            violations += 1;
        }
        // Threshold t_lo = a * b^(-K_j(B)): P(K_j(diff) > K_j(B)) = 1 - exp(-n_diff * t_lo)
        let t_lo = if b[i] == 0 {
            RATE_A
        } else {
            RATE_A * BASE_B.powi(-(b[i] as i32))
        };
        thresholds.push(t_lo);
    }

    if violations == 0 {
        return 1.0;
    }
    if violations == m {
        return 0.0;
    }

    let n_a = estimate_cardinality_slice(&a[..m]);
    if n_a <= 0.0 {
        return 0.0;
    }

    // Bisection for n_diff in [0.0, n_a] such that sum_j (1 - exp(-n_diff * t_lo_j)) == violations
    let target = violations as f64;
    let mut lo = 0.0_f64;
    let mut hi = n_a;

    // Expand upper bound if n_a slightly underestimated due to small m
    while thresholds
        .iter()
        .map(|&t| 1.0 - (-hi * t).exp())
        .sum::<f64>()
        < target
        && hi < 1e6
    {
        hi *= 2.0;
    }

    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        let expected_v: f64 = thresholds.iter().map(|&t| 1.0 - (-mid * t).exp()).sum();
        if expected_v < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }

    let _ = inv_b;
    let n_diff = 0.5 * (lo + hi);
    (1.0 - n_diff / n_a).clamp(0.0, 1.0)
}

/// Full-precision 16-register (`16-byte`) SetSketch identifier for a `Conflu` or `Clique`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConfluSketch {
    pub registers: [u8; SET_SKETCH_M],
}

impl ConfluSketch {
    /// Creates an all-zero (empty) [`ConfluSketch`].
    pub const fn empty() -> Self {
        Self {
            registers: [0; SET_SKETCH_M],
        }
    }

    /// Inserts a single `node_id` into `self.registers` via componentwise max.
    pub fn insert_node(&mut self, node_id: u64) {
        for (j, reg) in self.registers.iter_mut().enumerate() {
            let h = mix64(node_id ^ ((j as u64).wrapping_mul(0x517C_C1B7_2722_0A95)));
            let k = register_value_for_hash(h);
            if k > *reg {
                *reg = k;
            }
        }
    }
}

/// Wire-quantized SetSketch key (`2..=8 bytes` depending on [`PrecisionTier`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TruncatedConfluSketch {
    pub tier: PrecisionTier,
    pub registers: [u8; 8],
}

impl TruncatedConfluSketch {
    /// Returns the active slice of registers for this key's [`PrecisionTier`].
    #[inline]
    pub fn active_slice(&self) -> &[u8] {
        &self.registers[..active_registers_for_tier(self.tier)]
    }
}

impl TruncatedConfluKey for TruncatedConfluSketch {
    type Full = ConfluSketch;

    fn empty(tier: PrecisionTier) -> Self {
        Self {
            tier,
            registers: [0; 8],
        }
    }

    fn tier(&self) -> PrecisionTier {
        self.tier
    }

    fn truncate_to(&self, tier: PrecisionTier) -> Self {
        let mut out = Self {
            tier,
            registers: [0; 8],
        };
        let keep = active_registers_for_tier(tier).min(active_registers_for_tier(self.tier));
        out.registers[..keep].copy_from_slice(&self.registers[..keep]);
        out
    }

    fn rehydrate(&self) -> Self::Full {
        let mut full = ConfluSketch::empty();
        let len = active_registers_for_tier(self.tier);
        full.registers[..len].copy_from_slice(&self.registers[..len]);
        full
    }

    fn containment(&self, other: &Self) -> f64 {
        let len = active_registers_for_tier(self.tier).min(active_registers_for_tier(other.tier));
        estimate_directed_containment(&self.registers[..len], &other.registers[..len])
    }

    fn symmetric_containment(&self, other: &Self) -> f64 {
        let len = active_registers_for_tier(self.tier).min(active_registers_for_tier(other.tier));
        let c_ab = estimate_directed_containment(&self.registers[..len], &other.registers[..len]);
        let c_ba = estimate_directed_containment(&other.registers[..len], &self.registers[..len]);
        // Max of directional containments equals |A ∩ B| / min(|A|, |B|)
        c_ab.max(c_ba)
    }
}

impl ConfluId for ConfluSketch {
    type Truncated = TruncatedConfluSketch;

    fn from_nodes<I: IntoIterator<Item = u64>>(nodes: I) -> Option<Self> {
        let mut sketch = Self::empty();
        let mut any = false;
        for id in nodes {
            sketch.insert_node(id);
            any = true;
        }
        any.then_some(sketch)
    }

    fn is_empty(&self) -> bool {
        self.registers.iter().all(|&r| r == 0)
    }

    fn estimated_cardinality(&self) -> f64 {
        estimate_cardinality_slice(&self.registers)
    }
    fn merge_union(&mut self, other: &Self) {
        for (dst, &src) in self.registers.iter_mut().zip(other.registers.iter()) {
            if src > *dst {
                *dst = src;
            }
        }
    }
    fn containment(&self, other: &Self) -> f64 {
        estimate_directed_containment(&self.registers, &other.registers)
    }
    fn contains_node(&self, node_id: u64) -> Option<bool> {
        // If trailing registers (8..16) are all zero (e.g. rehydrated from a 64-bit key),
        // run the SD test strictly over the populated prefix so empty tail registers
        // do not trigger false monotonicity rejections.
        let active_len = if self.registers[8..].iter().all(|&r| r == 0) {
            8
        } else {
            SET_SKETCH_M
        };
        sd_membership_test(&self.registers[..active_len], node_id)
    }
    fn truncate(&self, tier: PrecisionTier) -> Self::Truncated {
        let mut out = TruncatedConfluSketch::empty(tier);
        let len = active_registers_for_tier(tier);
        out.registers[..len].copy_from_slice(&self.registers[..len]);
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_singleton_construction() {
        assert!(ConfluSketch::from_nodes(std::iter::empty()).is_none());

        let empty = ConfluSketch::empty();
        assert!(empty.is_empty());
        assert_eq!(empty.estimated_cardinality(), 0.0);
        assert_eq!(empty.contains_node(42), Some(false));

        let single = ConfluSketch::from_nodes([42]).unwrap();
        assert!(!single.is_empty());
        assert!(single.registers.iter().all(|&r| r >= 1));
        assert_eq!(single.contains_node(42), Some(true));
    }

    #[test]
    fn test_merge_union_idempotence_and_commutativity() {
        let a = ConfluSketch::from_nodes(1..=10).unwrap();
        let b = ConfluSketch::from_nodes(6..=15).unwrap();

        let mut ab = a.clone();
        ab.merge_union(&b);

        let mut ba = b.clone();
        ba.merge_union(&a);

        // Union is commutative
        assert_eq!(ab, ba);

        // Union is idempotent
        let mut ab_again = ab.clone();
        ab_again.merge_union(&b);
        assert_eq!(ab, ab_again);

        // Union equals constructing directly from 1..=15
        let direct = ConfluSketch::from_nodes(1..=15).unwrap();
        assert_eq!(ab, direct);
    }

    #[test]
    fn test_newton_raphson_cardinality_scaling() {
        // Test across small gatherings, medium cliques, and larger crowds
        for true_n in [5u64, 15, 40, 100] {
            let sketch = ConfluSketch::from_nodes(1000..(1000 + true_n)).unwrap();
            let est = sketch.estimated_cardinality();
            let rel_err = (est - (true_n as f64)).abs() / (true_n as f64);

            // With m = 16 registers and b = 1.12, standard error is ~1 / sqrt(16) = 25%;
            // allow generous 45% bound across deterministic seeds
            assert!(
                rel_err < 0.45,
                "cardinality estimate off for n={true_n}: got {est:.2} (rel_err={rel_err:.2})"
            );
        }
    }

    #[test]
    fn test_sd_membership_definite_present_absent_and_indeterminate() {
        // Small gathering: members should be Some(true), most non-members Some(false)
        let small = ConfluSketch::from_nodes([10, 20, 30]).unwrap();
        for member in [10, 20, 30] {
            assert_eq!(
                small.contains_node(member),
                Some(true),
                "expected member {member} to pass SD membership test"
            );
        }

        let mut definite_absent = 0;
        for candidate in 1000..1100 {
            let res = small.contains_node(candidate);
            // Should never falsely claim definite membership for non-members in a 3-node set
            assert_ne!(
                res,
                Some(true),
                "false positive Some(true) for non-member {candidate}"
            );
            if res == Some(false) {
                definite_absent += 1;
            }
        }
        assert!(
            definite_absent > 80,
            "expected >80% monotonicity rejections on a 3-node sketch, got {definite_absent}/100"
        );

        // Very large crowd: register ceilings saturate so random non-members may pass monotonicity
        // without triggering false Some(true) (yielding None = indeterminate instead)
        let huge = ConfluSketch::from_nodes(1..=5000).unwrap();
        let mut indeterminate_count = 0;
        for candidate in 100_000..100_100 {
            let res = huge.contains_node(candidate);
            if res.is_none() {
                indeterminate_count += 1;
            }
        }
        assert!(
            indeterminate_count > 0,
            "expected saturated sketch to return None (indeterminate) for some non-members"
        );
    }

    #[test]
    fn test_containment_and_asymmetric_crowd_subset() {
        // Small topic clique {1, 2, 3} embedded inside a larger crowd {1..=25}
        let clique = ConfluSketch::from_nodes([1, 2, 3]).unwrap();
        let crowd = ConfluSketch::from_nodes(1..=25).unwrap();
        let disjoint = ConfluSketch::from_nodes(500..=525).unwrap();

        // Self-containment is 1.0
        assert!((clique.containment(&clique) - 1.0).abs() < 1e-6);

        // Asymmetric containment C(clique <= crowd) should be high even when crowd >> clique
        let c_in_crowd = clique.containment(&crowd);
        assert!(
            c_in_crowd >= 0.70,
            "expected high asymmetric containment for subset in crowd, got {c_in_crowd:.3}"
        );

        // Disjoint sets should have low containment
        let c_disjoint = clique.containment(&disjoint);
        assert!(
            c_disjoint <= 0.25,
            "expected low containment for disjoint sets, got {c_disjoint:.3}"
        );
    }

    #[test]
    fn test_lora_precision_tiers_truncation_and_rehydration() {
        let full = ConfluSketch::from_nodes(10..=22).unwrap();

        let t64 = full.truncate(PrecisionTier::Bits64);
        let t48 = t64.truncate_to(PrecisionTier::Bits48);
        let t32 = t48.truncate_to(PrecisionTier::Bits32);
        let t16 = t32.truncate_to(PrecisionTier::Bits16);

        assert_eq!(t64.active_slice().len(), 8);
        assert_eq!(t48.active_slice().len(), 6);
        assert_eq!(t32.active_slice().len(), 4);
        assert_eq!(t16.active_slice().len(), 2);

        // Prefix registers must match identically across down-truncations
        assert_eq!(&t64.registers[..6], t48.active_slice());
        assert_eq!(&t48.registers[..4], t32.active_slice());
        assert_eq!(&t32.registers[..2], t16.active_slice());

        // Self symmetric containment is 1.0 at every precision tier
        assert!((t64.symmetric_containment(&t64) - 1.0).abs() < 1e-6);
        assert!((t48.symmetric_containment(&t48) - 1.0).abs() < 1e-6);
        assert!((t32.symmetric_containment(&t32) - 1.0).abs() < 1e-6);
        assert!((t16.symmetric_containment(&t16) - 1.0).abs() < 1e-6);

        // Rehydrated 64-bit key preserves register prefix and never rejects true members
        let rehydrated = t64.rehydrate();
        assert_eq!(&rehydrated.registers[..8], t64.active_slice());
        assert!(rehydrated.registers[8..].iter().all(|&r| r == 0));
        assert_ne!(rehydrated.contains_node(10), Some(false));
        assert_ne!(rehydrated.contains_node(999_999), Some(true));

        // On a small gathering (3 nodes), even an 8-register rehydrated key confirms membership
        let small_t64 = ConfluSketch::from_nodes([10, 11, 12])
            .unwrap()
            .truncate(PrecisionTier::Bits64)
            .rehydrate();
        assert_eq!(small_t64.contains_node(10), Some(true));
    }
}
