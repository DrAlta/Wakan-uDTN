impl WirelessNode<ProphetPacket, ProphetConfig> for ProphetNode {
    fn new(id: NodeId, config: ProphetConfig) -> Self {
        Self::new_with_config(id, config)
    }

    fn tick(
        &mut self,
        now: Time,
        recieved_packets: Vec<(RecievedTime, Rc<ProphetPacket>, Radio)>,
    ) -> Result<Vec<Transmission<ProphetPacket>>, String> {
        self.sent_this_tick.clear();
        age_preds(&mut self.preds, &mut self.last_age_update, now, &self.cfg);

        let mut transmissions: Vec<Transmission<ProphetPacket>> = Vec::new();
        let mut neighbors_this_tick: HashSet<NodeId> = HashSet::new();

        // periodic control (Hello, RIB)
        self.build_periodic_control(now, &mut transmissions);

        // process incoming
        for (_rt, packet_rc, _radio) in recieved_packets.into_iter() {
            match packet_rc.as_ref() {
                ProphetPacket::Hello { from, version } => {
                    neighbors_this_tick.insert(from.clone());
                    self.handle_hello(now, from, *version);
                }
                ProphetPacket::RibDict { from, dict } => {
                    neighbors_this_tick.insert(from.clone());
                    self.handle_rib_dict(now, from, dict);
                }
                ProphetPacket::Rib { from, entries } => {
                    neighbors_this_tick.insert(from.clone());
                    self.handle_rib(now, from, entries);
                }
                ProphetPacket::BundleOffer { from, bundles } => {
                    neighbors_this_tick.insert(from.clone());
                    let accepted = self.handle_bundle_offer(now, from, bundles);
                    if !accepted.is_empty() {
                        let pkt = ProphetPacket::BundleResponse {
                            from: self.id.clone(),
                            accepted,
                        };
                        transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
                    }
                }
                ProphetPacket::BundleResponse { from, accepted } => {
                    neighbors_this_tick.insert(from.clone());
                    self.handle_bundle_response(now, from, accepted);
                }
                ProphetPacket::Data { from, bundle } => {
                    neighbors_this_tick.insert(from.clone());
                    self.handle_data(now, from, bundle);
                }
                ProphetPacket::Error { .. } => {
                    // ignore for now
                }
            }
        }

        // offers + data
        self.build_offers_and_data(now, &neighbors_this_tick, &mut transmissions);

        Ok(transmissions)
    }
}
