//! Distance-adaptive wire truncation (`8B`, `6B`, `4B`, `2B`) and bias-corrected
//! containment comparisons for [`FracMinHashId`].

use crate::wakan::modules::conflu::PrecisionTier;

use super::{sketch::ALL_FRESH_NIBBLES, FracMinHashId};

/// A compact, prefix-truncatable FracMinHash wire identifier packed into `8`, `6`, `4`, or `2` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TruncatedFmhId {
    /// Wire precision tier governing slot count and bit width.
    pub tier: PrecisionTier,
    /// Number of active fingerprint slots (`0..=4`).
    pub len: u8,
    /// Right-aligned MSB-truncated fingerprints in ascending order (`0` indicates unused slot).
    pub slots: [u16; 4],
}

impl TruncatedFmhId {
    /// Quantizes a [`FracMinHashId`] into the specified [`PrecisionTier`].
    pub fn from_sketch(sketch: &FracMinHashId, tier: PrecisionTier) -> Self {
        let max_slots = tier.slot_count();
        let bits = tier.bits_per_slot();
        let shift = 64 - bits;
        let mut slots = [0u16; 4];
        let count = sketch.hashes.len().min(max_slots);

        for (i, &h) in sketch.hashes.iter().take(count).enumerate() {
            let raw = (h >> shift) as u16;
            slots[i] = raw.max(1);
        }

        Self {
            tier,
            len: count as u8,
            slots,
        }
    }

    /// Progressively truncates an already-quantized ID to a coarser [`PrecisionTier`]
    /// by dropping trailing slots and least-significant fingerprint bits.
    pub fn truncate_to(&self, target: PrecisionTier) -> Self {
        if target >= self.tier {
            return *self;
        }
        let max_slots = target.slot_count();
        let src_bits = self.tier.bits_per_slot();
        let dst_bits = target.bits_per_slot();
        let shift = src_bits.saturating_sub(dst_bits);

        let count = (self.len as usize).min(max_slots);
        let mut slots = [0u16; 4];
        for (i, slot) in slots.iter_mut().enumerate().take(count) {
            *slot = (self.slots[i] >> shift).max(1);
        }

        Self {
            tier: target,
            len: count as u8,
            slots,
        }
    }

    /// Rehydrates a [`TruncatedFmhId`] into an in-memory [`FracMinHashId`] by placing each
    /// quantized fingerprint at the midpoint of its 64-bit hash bucket.
    pub fn rehydrate(&self) -> FracMinHashId {
        let bits = self.tier.bits_per_slot();
        let shift = 64 - bits;
        let half_step = 1u64 << (shift - 1);

        let hashes: Vec<u64> = self.slots[..self.len as usize]
            .iter()
            .map(|&fp| ((fp as u64) << shift) | half_step)
            .collect();

        FracMinHashId {
            hashes,
            freshness_nibbles: ALL_FRESH_NIBBLES,
            capacity: self.tier.slot_count(),
        }
    }

    /// Computes bias-corrected containment $\hat{C}(\text{self} \subseteq \text{other}) \in [0.0, 1.0]$
    /// directly on wire-quantized IDs, aligning both to the coarser [`PrecisionTier`] and
    /// subtracting random $2^{-b}$ fingerprint collision bias.
    pub fn containment(&self, other: &Self) -> f64 {
        if self.len == 0 || other.len == 0 {
            return 0.0;
        }

        let common_tier = self.tier.min(other.tier);
        let a = self.truncate_to(common_tier);
        let b = other.truncate_to(common_tier);

        let b_cap = common_tier.slot_count();
        let b_max = if (b.len as usize) >= b_cap {
            b.slots[(b.len as usize) - 1]
        } else {
            u16::MAX
        };

        let a_valid: Vec<u16> = a.slots[..a.len as usize]
            .iter()
            .copied()
            .filter(|&fp| fp <= b_max)
            .collect();

        if a_valid.is_empty() {
            return 0.0;
        }

        let b_slice = &b.slots[..b.len as usize];
        let matches = a_valid
            .iter()
            .filter(|fp| b_slice.binary_search(fp).is_ok())
            .count();

        let raw_c = (matches as f64) / (a_valid.len() as f64);

        let bits = common_tier.bits_per_slot() as f64;
        let fp_prob = ((b.len as f64) * 2.0_f64.powf(-bits)).min(0.95);
        ((raw_c - fp_prob) / (1.0 - fp_prob)).clamp(0.0, 1.0)
    }

    /// Symmetric max-containment $\max(\hat{C}(A \subseteq B), \hat{C}(B \subseteq A)) \in [0.0, 1.0]$.
    pub fn symmetric_containment(&self, other: &Self) -> f64 {
        self.containment(other).max(other.containment(self))
    }

    /// Packs the truncated ID into big-endian wire bytes (`8`, `6`, `4`, or `2` bytes).
    pub fn to_bytes(&self) -> Vec<u8> {
        match self.tier {
            PrecisionTier::Bits64 => {
                let mut out = Vec::with_capacity(8);
                for &s in &self.slots {
                    out.extend_from_slice(&s.to_be_bytes());
                }
                out
            }
            PrecisionTier::Bits48 => {
                let packed: u64 = ((self.slots[0] as u64 & 0x0FFF) << 36)
                    | ((self.slots[1] as u64 & 0x0FFF) << 24)
                    | ((self.slots[2] as u64 & 0x0FFF) << 12)
                    | (self.slots[3] as u64 & 0x0FFF);
                packed.to_be_bytes()[2..8].to_vec()
            }
            PrecisionTier::Bits32 => vec![
                self.slots[0] as u8,
                self.slots[1] as u8,
                self.slots[2] as u8,
                self.slots[3] as u8,
            ],
            PrecisionTier::Bits16 => vec![self.slots[0] as u8, self.slots[1] as u8],
        }
    }

    /// Unpacks a [`TruncatedFmhId`] from big-endian wire bytes according to `tier`.
    pub fn from_bytes(bytes: &[u8], tier: PrecisionTier) -> Option<Self> {
        if bytes.len() != tier.byte_len() {
            return None;
        }
        let mut slots = [0u16; 4];
        match tier {
            PrecisionTier::Bits64 => {
                for i in 0..4 {
                    slots[i] = u16::from_be_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
                }
            }
            PrecisionTier::Bits48 => {
                let mut buf = [0u8; 8];
                buf[2..8].copy_from_slice(bytes);
                let packed = u64::from_be_bytes(buf);
                slots[0] = ((packed >> 36) & 0x0FFF) as u16;
                slots[1] = ((packed >> 24) & 0x0FFF) as u16;
                slots[2] = ((packed >> 12) & 0x0FFF) as u16;
                slots[3] = (packed & 0x0FFF) as u16;
            }
            PrecisionTier::Bits32 => {
                for i in 0..4 {
                    slots[i] = bytes[i] as u16;
                }
            }
            PrecisionTier::Bits16 => {
                slots[0] = bytes[0] as u16;
                slots[1] = bytes[1] as u16;
            }
        }

        let len = slots[..tier.slot_count()]
            .iter()
            .take_while(|&&s| s != 0)
            .count() as u8;

        Some(Self { tier, len, slots })
    }
}
