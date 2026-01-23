use crate::{Set, wakan::{Time, modules::approach::{Approach, ApproachHop, ApproachPacket, ApproachPath}}};

impl<NodeAddress: Clone + Ord> Approach<NodeAddress> {
    pub fn find_approach_for(
        &self,
        with: NodeAddress,
        time: Time,
        path: &ApproachPath<NodeAddress>,
    ) -> Vec<ApproachPacket<NodeAddress>> {
        let mut ret = Vec::new();

        for (addres_of_node_with_meeting, times_of_meetings) in self.meetings_with_nodes.iter().filter(
            |(_, times)| 
            times.iter().any(|x| x <= &time)
        ){
            let time_of_relevant_meetings: Set<Time> = times_of_meetings.iter().filter_map(
                |y|
                {
                    if y <= &time{
                        Some(y.clone())
                    } else {
                        None
                    }
                }
            ).collect();

            // send the meetings that are before our last meeting with the questioned node
            let last_meeting = *time_of_relevant_meetings.iter().max().expect("we filtered out any meetings that didn't have a time equal or less that time");

            let new: ApproachPath<NodeAddress> = ApproachPath(
                time_of_relevant_meetings.into_iter().map(
                    |x| 
                    (
                        x, 
                        Set::from([ApproachHop::new(
                            self.node_id.clone(), 
                            addres_of_node_with_meeting.clone()
                        )])
                    )
                )
                .collect()
            );


            let mut path1  = path.copy_with_meeting_after_time_removed(last_meeting);
            path1.append(new);

            ret.push(ApproachPacket::QueryForApproach {
                address_of_node_being_queried: addres_of_node_with_meeting.clone(),
                with: with.clone(), 
                time, 
                path: path1
            })
        }
        ret
    }
}