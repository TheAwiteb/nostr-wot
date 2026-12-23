// Copyright (c) 2026, Awiteb <a@4rs.nl>
//     lightweight nostr Web of Trust library
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

use std::collections::HashSet;

use petgraph::{Direction, graph::NodeIndex, visit::EdgeRef};

use crate::relations::Relation;

#[easy_ext::ext(BasicOperationsExt)]
pub impl crate::GraphType {
    /// Finds the neighboring nodes of `source` based on the given `relation`
    /// and `direction`.
    ///
    /// For [`Direction::Outgoing`], returns nodes that `source` has the
    /// relation **to**. For [`Direction::Incoming`], returns nodes that
    /// have the relation **to** `source`.
    fn get_matches_neighbors(
        &self,
        source: NodeIndex,
        relation: Relation,
        direction: Direction,
    ) -> impl Iterator<Item = NodeIndex> {
        self.edges_directed(source, direction)
            .filter_map(move |edge| {
                if edge.weight() == &(relation as u8) {
                    if direction == Direction::Outgoing {
                        Some(edge.target())
                    } else {
                        Some(edge.source())
                    }
                } else {
                    None
                }
            })
    }

    /// Counts how many nodes within the source's following hops (up to
    /// `max_hops`) have the given `relation` to the target.
    ///
    /// A node is counted if it is reachable from `source` in at most `max_hops`
    /// hops by following outgoing `Follow` edges and has an edge with
    /// `relation` pointing to `target`. Each node is counted at most once, even
    /// if it is reachable through multiple paths.
    ///
    /// # Time Complexity
    /// O(V + E), where V is the vertices reachable from `source` within
    /// `max_hops` and E includes their outgoing edges plus the incoming edges
    /// of `target`.
    ///
    /// # Space Complexity
    /// O(V) for the visited set, BFS frontiers, and target incoming neighbors.
    fn count_matches_in_hops(
        &self,
        source: NodeIndex,
        target: NodeIndex,
        relation: Relation,
        max_hops: u8,
    ) -> usize {
        // Early return if either node doesn't exist in the graph
        if self.node_weight(source).is_none() || self.node_weight(target).is_none() {
            return 0;
        }

        // Collect all nodes that have the specified relation pointing TO the target.
        // Using HashSet for O(1) lookup performance during the BFS traversal.
        // Example: if relation=Follow, this contains all nodes that follow the target.
        let target_incoming: HashSet<NodeIndex> = self
            .get_matches_neighbors(target, relation, Direction::Incoming)
            .collect();

        // if no nodes have this relation to target, there's nothing to count
        if target_incoming.is_empty() {
            return 0;
        }

        if max_hops == 0 {
            return usize::from(target_incoming.contains(&source));
        }

        // Track visited nodes to prevent counting the same node multiple times
        // and prevent duplicates from entering the BFS frontier.
        let mut visited = HashSet::from([source]);

        // BFS frontier: nodes at the current hop level
        let mut current_level = vec![source];
        let mut count = 0;

        // Traverse up to max_hops levels (inclusive of hop 0 which is the source)
        // Hop 0: source node
        // Hop 1: nodes directly followed by source
        // Hop N: nodes N steps away from source via Follow edges
        for hop in 0..=max_hops {
            for node in &current_level {
                if target_incoming.contains(node) {
                    count += 1;
                }
            }

            // Skip building next level on final iteration
            if hop == max_hops {
                break;
            }

            // Build the next level of the BFS frontier by collecting all outgoing
            // Follow edges from current level nodes. Mark nodes as visited when
            // enqueued so duplicates never enter the frontier.
            let mut next_level = Vec::new();
            for node in &current_level {
                for neighbor in
                    self.get_matches_neighbors(*node, Relation::Follow, Direction::Outgoing)
                {
                    if visited.insert(neighbor) {
                        next_level.push(neighbor);
                    }
                }
            }
            current_level = next_level;

            // if no more nodes to explore, exit early
            if current_level.is_empty() {
                break;
            }
        }

        count
    }
}
