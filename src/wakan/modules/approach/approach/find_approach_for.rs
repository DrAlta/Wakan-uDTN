use crate::{
    wakan::{
        modules::approach::{Approach, ApproachHop, ApproachPacket, ApproachPath},
        Time,
    },
    Set,
};

impl<NodeAddress: Clone + Ord> Approach<NodeAddress> {
    pub fn find_approach_for(
        &self,
        with: NodeAddress,
        deadline: Time,
        path: &ApproachPath<NodeAddress>,
    ) -> Vec<ApproachPacket<NodeAddress>> {
        let mut ret = Vec::new();

        // loop though all the nodes I'm meeting before the deadline and the times of those meetings
        for (addres_of_node_with_meeting, times_of_meetings) in self
            .meetings_with_nodes
            .iter()
            .filter(|(_, times)| times.iter().any(|x| x <= &deadline))
        {
            // get the meetings that are before the deadline
            let time_of_relevant_meetings: Set<Time> = times_of_meetings
                .iter()
                .filter_map(|y| {
                    if y <= &deadline {
                        Some(y.clone())
                    } else {
                        None
                    }
                })
                .collect();

            // get the time of the last meeting with this node before the deadline
            let last_meeting = *time_of_relevant_meetings.iter().max().expect(
                "we filtered out any meetings that didn't have a time equal or less that time",
            );

            // construct a new approach path that is the same as the old one but with any meetings after the last meeting with this node removed
            let mut new = path.copy_with_meeting_after_time_removed(last_meeting);

            // add the meeting we plan to have with this node
            for time in time_of_relevant_meetings {
                new.insert(
                    time,
                    ApproachHop::new(self.node_id.clone(), addres_of_node_with_meeting.clone()),
                );
            }

            ret.push(ApproachPacket::QueryForApproach {
                address_of_node_being_queried: addres_of_node_with_meeting.clone(),
                with: with.clone(),
                time: deadline,
                path: new,
            })
        }
        ret
    }
}
