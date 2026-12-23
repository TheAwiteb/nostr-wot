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

use std::io::{self, Cursor, Read, Write};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use petgraph::graph::NodeIndex;

use crate::{error::GraphSerializationError, relations::Relation};

/// Maximum capacity preallocated from untrusted serialized capacities.
///
/// At this cap, the node and edge vectors preallocate just under 10 MiB in
/// the worst case.
pub(crate) const MAX_PREALLOCATED_CAPACITY: usize = 284 * 1024;

fn bounded_capacity(raw: u64) -> usize {
    usize::try_from(raw)
        .unwrap_or(usize::MAX)
        .min(MAX_PREALLOCATED_CAPACITY)
}

fn map_read_error(error: io::Error, expected_size: usize) -> crate::error::Error {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        GraphSerializationError::InsufficientData(expected_size).into()
    } else {
        crate::error::Error::Io(error)
    }
}

fn node_index(raw: u32, node_count: usize) -> Result<NodeIndex, GraphSerializationError> {
    let index = usize::try_from(raw)
        .ok()
        .filter(|&index| index < node_count)
        .ok_or(GraphSerializationError::NodeNotFound(u64::from(raw)))?;

    Ok(NodeIndex::new(index))
}

/// Export the graph nodes and edges in a binary format (little-endian)
///
/// Format:
/// - 8 bytes: nodes capacity
/// - 8 bytes: edges capacity
/// - 8 bytes: number of nodes
/// - 8 bytes: number of edges
/// - N * 8 bytes: node weights
/// - E * 9 bytes: edges (4 bytes source index, 1 byte relation, 4 bytes target
///   index)
pub fn export_graph<W: Write>(
    graph: &crate::GraphType,
    writer: &mut W,
) -> Result<(), crate::error::Error> {
    let nodes = graph.raw_nodes();
    let edges = graph.raw_edges();
    let (nodes_capacity, edges_capacity) = graph.capacity();

    // Write header
    writer.write_u64::<LittleEndian>(nodes_capacity as u64)?;
    writer.write_u64::<LittleEndian>(edges_capacity as u64)?;
    writer.write_u64::<LittleEndian>(nodes.len() as u64)?;
    writer.write_u64::<LittleEndian>(edges.len() as u64)?;

    // Write nodes
    for node in nodes {
        writer.write_u64::<LittleEndian>(node.weight)?;
    }

    // Write edges
    for edge in edges {
        writer.write_u32::<LittleEndian>(edge.source().index() as u32)?;
        writer.write_u8(edge.weight)?;
        writer.write_u32::<LittleEndian>(edge.target().index() as u32)?;
    }

    Ok(())
}

/// Import the graph from binary format
pub fn import_graph<R: Read>(mut data: R) -> Result<crate::GraphType, crate::error::Error> {
    let mut header = [0u8; 32];
    data.read_exact(&mut header)
        .map_err(|err| map_read_error(err, 32))?;
    let mut header = Cursor::new(header);

    // The serialized capacities come from untrusted input, so clamp them before
    // using them as preallocation hints.
    let nodes_capacity = bounded_capacity(header.read_u64::<LittleEndian>()?);
    let edges_capacity = bounded_capacity(header.read_u64::<LittleEndian>()?);
    let num_nodes = usize::try_from(header.read_u64::<LittleEndian>()?)
        .map_err(|_| GraphSerializationError::InvalidHeader("node count overflows usize"))?;
    let num_edges = usize::try_from(header.read_u64::<LittleEndian>()?)
        .map_err(|_| GraphSerializationError::InvalidHeader("edge count overflows usize"))?;

    let expected_size = num_nodes
        .checked_mul(8)
        .and_then(|nodes_size| {
            num_edges
                .checked_mul(9)
                .and_then(|edges_size| nodes_size.checked_add(edges_size))
        })
        .and_then(|size| size.checked_add(32))
        .ok_or(GraphSerializationError::InvalidHeader(
            "graph size overflows usize",
        ))?;

    let mut graph = crate::GraphType::with_capacity(nodes_capacity, edges_capacity);

    // Read nodes
    for _ in 0..num_nodes {
        let weight = data
            .read_u64::<LittleEndian>()
            .map_err(|err| map_read_error(err, expected_size))?;
        graph.add_node(weight);
    }

    // Read edges
    for _ in 0..num_edges {
        let source_index = data
            .read_u32::<LittleEndian>()
            .map_err(|err| map_read_error(err, expected_size))?;
        let relation = Relation::try_from(
            data.read_u8()
                .map_err(|err| map_read_error(err, expected_size))?,
        )?;
        let target_index = data
            .read_u32::<LittleEndian>()
            .map_err(|err| map_read_error(err, expected_size))?;

        let source_idx = node_index(source_index, graph.node_count())?;
        let target_idx = node_index(target_index, graph.node_count())?;

        graph.add_edge(source_idx, target_idx, relation as u8);
    }

    Ok(graph)
}
