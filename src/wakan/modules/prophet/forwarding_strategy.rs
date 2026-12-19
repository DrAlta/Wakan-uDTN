#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ForwardingStrategy {
    #[default]
    Grtr, // Forward if P(b,d) > P(a,d)
    Gtmx,     // GRTR + forward count < NF_max
    Gthr,     // GRTR + P(b,d) > P_thresh
    GrtrPlus, // GRTR + P(b,d) > P_max
    GtmxPlus, // GTMX + P(b,d) > P_max
    GrtrSort, // GRTR ordered descending by P(b,d) - P(a,d)
    GrtrMax,  // GRTR ordered descending by P(b,d)
}
