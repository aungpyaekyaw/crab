use super::history::Commit;

#[derive(Clone, Debug)]
pub(super) struct Edge {
    pub from: (usize, f32),
    pub to: (usize, f32),
    pub color: usize,
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub lane: usize,
    pub color: usize,
    pub edges: Vec<Edge>,
}

pub(super) fn layout(commits: &[Commit]) -> (Vec<Row>, usize) {
    let mut lanes: Vec<Option<(String, usize)>> = Vec::new();
    let mut next_color = 0;
    let mut width = 1;
    let mut rows = Vec::with_capacity(commits.len());
    for commit in commits {
        let existing = lanes
            .iter()
            .position(|entry| entry.as_ref().is_some_and(|(id, _)| id == &commit.id));
        let lane = existing.unwrap_or_else(|| insert(&mut lanes, &commit.id, &mut next_color));
        let color = lanes[lane].as_ref().unwrap().1;
        let mut edges = Vec::new();
        // A new branch tip has no incoming edge; every other active lane continues through this row.
        if existing.is_some() {
            edges.push(Edge {
                from: (lane, 0.),
                to: (lane, 0.5),
                color,
            });
        }
        for (index, entry) in lanes.iter().enumerate() {
            if index != lane
                && let Some((_, color)) = entry
            {
                edges.push(Edge {
                    from: (index, 0.),
                    to: (index, 1.),
                    color: *color,
                });
            }
        }
        lanes[lane] = None;
        for (index, parent) in commit.parents.iter().enumerate() {
            let target = lanes
                .iter()
                .position(|entry| entry.as_ref().is_some_and(|(id, _)| id == parent))
                .unwrap_or_else(|| {
                    if index == 0 {
                        lanes[lane] = Some((parent.clone(), color));
                        lane
                    } else {
                        insert(&mut lanes, parent, &mut next_color)
                    }
                });
            edges.push(Edge {
                from: (lane, 0.5),
                to: (target, 1.),
                color: lanes[target].as_ref().unwrap().1,
            });
        }
        width = width.max(lanes.len()).max(lane + 1);
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(Row { lane, color, edges });
    }
    (rows, width)
}

// Keep both ends of long connections; lane positions remain stable when toggling.
pub(super) fn cut_long_edges(rows: &mut [Row]) {
    for start in 0..rows.len() {
        let edges = rows[start].edges.clone();
        for edge in edges {
            if edge.from.0 != edge.to.0 || edge.from.1 != 0. || edge.to.1 != 1. {
                continue;
            }
            let matches = |candidate: &Edge| {
                candidate.from == edge.from
                    && candidate.to == edge.to
                    && candidate.color == edge.color
            };
            let end = start
                + rows[start..]
                    .iter()
                    .take_while(|row| row.edges.iter().any(&matches))
                    .count();
            if end - start <= 6 {
                continue;
            }
            rows[start]
                .edges
                .iter_mut()
                .find(|e| matches(e))
                .unwrap()
                .to
                .1 = 0.35;
            rows[end - 1]
                .edges
                .iter_mut()
                .find(|e| matches(e))
                .unwrap()
                .from
                .1 = 0.65;
            for row in &mut rows[start + 1..end - 1] {
                row.edges.retain(|e| !matches(e));
            }
        }
    }
}

fn insert(lanes: &mut Vec<Option<(String, usize)>>, id: &str, next_color: &mut usize) -> usize {
    let lane = lanes
        .iter()
        .position(Option::is_none)
        .unwrap_or(lanes.len());
    let entry = Some((id.to_owned(), *next_color));
    *next_color += 1;
    if lane == lanes.len() {
        lanes.push(entry);
    } else {
        lanes[lane] = entry;
    }
    lane
}

#[cfg(test)]
mod tests;
