use super::{ToroidalDist2D, MAX_TOROIDAL_SD, MIN_SD};

/// Distance-adaptive bit precision tiers for LoRa wire transmission.
///
/// As hop distance increases, least-significant bits are dropped from each of the
/// four components (`mean.x`, `mean.y`, `sd.x`, `sd.y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PrecisionTier {
    /// 64 bits total (16 bits per component; 4 nybbles each).
    Bits64 = 16,
    /// 48 bits total (12 bits per component; 3 nybbles each).
    Bits48 = 12,
    /// 32 bits total (8 bits per component; 2 nybbles each).
    Bits32 = 8,
    /// 16 bits total (4 bits per component; 1 nybble each).
    Bits16 = 4,
}

impl PrecisionTier {
    /// Number of bits allocated to each of the 4 distribution components.
    #[inline]
    pub const fn bits_per_component(self) -> u8 {
        self as u8
    }

    /// Total wire size in bytes (`8`, `6`, `4`, or `2`).
    #[inline]
    pub const fn byte_len(self) -> usize {
        (self.bits_per_component() as usize * 4) / 8
    }

    /// Selects the appropriate precision tier for a given hop distance.
    pub const fn for_hop_distance(hops: usize) -> Self {
        match hops {
            0..=1 => PrecisionTier::Bits64,
            2..=5 => PrecisionTier::Bits48,
            6..=13 => PrecisionTier::Bits32,
            _ => PrecisionTier::Bits16,
        }
    }
}

/// A quantized `ToroidalDist2D` packed at 64, 48, 32, or 16 bits.
///
/// Each component is stored as a `u16` right-aligned to `tier.bits_per_component()` bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TruncatedDistId {
    pub tier: PrecisionTier,
    pub mean_x: u16,
    pub mean_y: u16,
    pub sd_x: u16,
    pub sd_y: u16,
}

impl TruncatedDistId {
    /// Quantizes a `ToroidalDist2D` into the specified `PrecisionTier`.
    pub fn from_dist(dist: &ToroidalDist2D, tier: PrecisionTier) -> Self {
        let bits = tier.bits_per_component();
        let quantize_unit = |val: f64| -> u16 {
            let v = val.rem_euclid(1.0);
            let levels = 1u32 << bits;
            let q = (v * (levels as f64)).floor() as u32;
            q.min(levels - 1) as u16
        };

        let quantize_sd = |sd: f64| -> u16 {
            let norm = (sd.clamp(MIN_SD, MAX_TOROIDAL_SD) / MAX_TOROIDAL_SD).clamp(0.0, 1.0);
            let levels = 1u32 << bits;
            let q = (norm * (levels as f64)).floor() as u32;
            q.min(levels - 1) as u16
        };

        Self {
            tier,
            mean_x: quantize_unit(dist.mean.0),
            mean_y: quantize_unit(dist.mean.1),
            sd_x: quantize_sd(dist.sd.0),
            sd_y: quantize_sd(dist.sd.1),
        }
    }

    /// Progressively truncates an already-quantized ID to a coarser `PrecisionTier`
    /// by dropping the least significant bits of each component.
    pub fn truncate_to(&self, target: PrecisionTier) -> Self {
        let src_bits = self.tier.bits_per_component();
        let dst_bits = target.bits_per_component();
        if dst_bits >= src_bits {
            return *self;
        }
        let shift = src_bits - dst_bits;
        Self {
            tier: target,
            mean_x: self.mean_x >> shift,
            mean_y: self.mean_y >> shift,
            sd_x: self.sd_x >> shift,
            sd_y: self.sd_y >> shift,
        }
    }

    /// Rehydrates the quantized ID back into a continuous `ToroidalDist2D`, placing
    /// each value at the exact midpoint of its quantized bin.
    pub fn rehydrate(&self) -> ToroidalDist2D {
        let bits = self.tier.bits_per_component();
        let levels = (1u32 << bits) as f64;

        let dequant_unit = |q: u16| -> f64 { ((q as f64) + 0.5) / levels };
        let dequant_sd = |q: u16| -> f64 {
            ((((q as f64) + 0.5) / levels) * MAX_TOROIDAL_SD).clamp(MIN_SD, MAX_TOROIDAL_SD)
        };

        ToroidalDist2D::new(
            (dequant_unit(self.mean_x), dequant_unit(self.mean_y)),
            (dequant_sd(self.sd_x), dequant_sd(self.sd_y)),
        )
    }

    /// Packs the truncated ID into big-endian wire bytes (`8`, `6`, `4`, or `2` bytes).
    pub fn to_bytes(&self) -> Vec<u8> {
        match self.tier {
            PrecisionTier::Bits64 => {
                let mut out = Vec::with_capacity(8);
                out.extend_from_slice(&self.mean_x.to_be_bytes());
                out.extend_from_slice(&self.mean_y.to_be_bytes());
                out.extend_from_slice(&self.sd_x.to_be_bytes());
                out.extend_from_slice(&self.sd_y.to_be_bytes());
                out
            }
            PrecisionTier::Bits48 => {
                let packed: u64 = ((self.mean_x as u64 & 0x0FFF) << 36)
                    | ((self.mean_y as u64 & 0x0FFF) << 24)
                    | ((self.sd_x as u64 & 0x0FFF) << 12)
                    | (self.sd_y as u64 & 0x0FFF);
                packed.to_be_bytes()[2..8].to_vec()
            }
            PrecisionTier::Bits32 => vec![
                self.mean_x as u8,
                self.mean_y as u8,
                self.sd_x as u8,
                self.sd_y as u8,
            ],
            PrecisionTier::Bits16 => vec![
                ((self.mean_x as u8 & 0x0F) << 4) | (self.mean_y as u8 & 0x0F),
                ((self.sd_x as u8 & 0x0F) << 4) | (self.sd_y as u8 & 0x0F),
            ],
        }
    }

    /// Unpacks a `TruncatedDistId` from big-endian wire bytes according to `tier`.
    pub fn from_bytes(bytes: &[u8], tier: PrecisionTier) -> Option<Self> {
        if bytes.len() != tier.byte_len() {
            return None;
        }
        Some(match tier {
            PrecisionTier::Bits64 => Self {
                tier,
                mean_x: u16::from_be_bytes([bytes[0], bytes[1]]),
                mean_y: u16::from_be_bytes([bytes[2], bytes[3]]),
                sd_x: u16::from_be_bytes([bytes[4], bytes[5]]),
                sd_y: u16::from_be_bytes([bytes[6], bytes[7]]),
            },
            PrecisionTier::Bits48 => {
                let mut buf = [0u8; 8];
                buf[2..8].copy_from_slice(bytes);
                let packed = u64::from_be_bytes(buf);
                Self {
                    tier,
                    mean_x: ((packed >> 36) & 0x0FFF) as u16,
                    mean_y: ((packed >> 24) & 0x0FFF) as u16,
                    sd_x: ((packed >> 12) & 0x0FFF) as u16,
                    sd_y: (packed & 0x0FFF) as u16,
                }
            }
            PrecisionTier::Bits32 => Self {
                tier,
                mean_x: bytes[0] as u16,
                mean_y: bytes[1] as u16,
                sd_x: bytes[2] as u16,
                sd_y: bytes[3] as u16,
            },
            PrecisionTier::Bits16 => Self {
                tier,
                mean_x: ((bytes[0] >> 4) & 0x0F) as u16,
                mean_y: (bytes[0] & 0x0F) as u16,
                sd_x: ((bytes[1] >> 4) & 0x0F) as u16,
                sd_y: (bytes[1] & 0x0F) as u16,
            },
        })
    }
}
