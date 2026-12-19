#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueuePolicy {
    #[default]
    Fifo, // Evict oldest bundle first
    Mofo,       // Evict most forwarded bundle (highest forward_count)
    Mopr,       // Evict highest cumulative favorability (fp)
    LinearMopr, // Evict highest linearly weighted favorability
    Shli,       // Evict shortest remaining lifetime (ttl)
    Lepr,       // Evict lowest local delivery predictability P(a,d)
}
