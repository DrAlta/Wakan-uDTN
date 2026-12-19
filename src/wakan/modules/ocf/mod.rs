mod ocf_config;
pub use ocf_config::OcfConfig;
mod ocf_packet;
pub use ocf_packet::{
    pack_conflu_hint, BundleTarget, OcfBundle, OcfControlPlanePacket, OcfMulePacket,
};
mod ocf_router;
pub use ocf_router::OcfRouter;

#[cfg(test)]
mod tests;
