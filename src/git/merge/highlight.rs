use gpui_kit::{
    component::input::{
        EditorState, LineDecoration, LineDecorationCollection, LineDecorationProvider,
    },
    *,
};
use similar::{ChangeTag, TextDiff};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    rc::Rc,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Color {
    Added,
    Deleted,
}
struct Lines(BTreeMap<usize, Color>, BTreeSet<usize>);
impl LineDecorationProvider for Lines {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let mut decorations: BTreeMap<_, _> = self
            .0
            .range(rows.clone())
            .map(|(&row, color)| {
                (
                    row,
                    LineDecoration::new(row).with_background(
                        rgb(match color {
                            Color::Added => 0x194b35,
                            Color::Deleted => 0x642c36,
                        })
                        .into(),
                    ),
                )
            })
            .collect();
        for &row in self.1.range(rows) {
            let decoration = decorations
                .remove(&row)
                .unwrap_or_else(|| LineDecoration::new(row));
            decorations.insert(
                row,
                decoration.with_gutter_icon("icons/triangle-alert.svg", rgb(0xe5b567).into()),
            );
        }
        decorations.into_values().collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

pub(super) struct Highlights {
    ours: LineDecorationCollection,
    result: LineDecorationCollection,
    theirs: LineDecorationCollection,
}
impl Highlights {
    pub fn new(
        ours: &Entity<EditorState>,
        result: &Entity<EditorState>,
        theirs: &Entity<EditorState>,
        cx: &mut App,
    ) -> Self {
        let mut create = |input: &Entity<EditorState>| {
            input.update(cx, |input, cx| {
                input.create_line_decorations_collection(
                    Rc::new(Lines(BTreeMap::new(), BTreeSet::new())),
                    cx,
                )
            })
        };
        Self {
            ours: create(ours),
            result: create(result),
            theirs: create(theirs),
        }
    }
    pub fn update(
        &self,
        ours: &str,
        result: &str,
        theirs: &str,
        marker_size: usize,
        cx: &mut App,
    ) -> Vec<[usize; 3]> {
        let (mut left, right) = changed_lines(ours, theirs);
        let (removed, mut middle) = changed_lines(ours, result);
        left.extend(removed);
        let mut section = None;
        let (start, separator, end, base) = (
            "<".repeat(marker_size),
            "=".repeat(marker_size),
            ">".repeat(marker_size),
            "|".repeat(marker_size),
        );
        for (row, line) in result.lines().enumerate() {
            if line.starts_with(&start) {
                section = Some(Color::Deleted);
                middle.remove(&row);
            } else if line.starts_with(&separator) {
                section = Some(Color::Added);
                middle.remove(&row);
            } else if line.starts_with(&end) || line.starts_with(&base) {
                section = None;
                middle.remove(&row);
            } else if let Some(color) = section {
                middle.insert(row, color);
            }
        }
        let locations = conflict_locations(ours, result, theirs, marker_size);
        let rows = |pane| locations.iter().map(|location| location[pane]).collect();
        self.ours.set_provider(Rc::new(Lines(left, rows(0))), cx);
        self.result
            .set_provider(Rc::new(Lines(middle, rows(1))), cx);
        self.theirs.set_provider(Rc::new(Lines(right, rows(2))), cx);
        locations
    }
}

// Project the remaining conflicts onto each side before aligning lines. Context
// disambiguates repeated text, and diff alignment accounts for already accepted
// blocks and non-conflicting changes present only in the result.
fn conflict_locations(
    ours: &str,
    result: &str,
    theirs: &str,
    marker_size: usize,
) -> Vec<[usize; 3]> {
    let blocks = super::blocks(result, marker_size);
    if blocks.is_empty() {
        return Vec::new();
    }
    let mut locations: Vec<_> = blocks
        .iter()
        .map(|block| [0, line_at(result, block.range.start), 0])
        .collect();
    for (pane, side) in [(0, ours), (2, theirs)] {
        let mut projected = String::new();
        let mut starts = Vec::new();
        let mut end = 0;
        for block in &blocks {
            projected.push_str(&result[end..block.range.start]);
            starts.push(projected.len());
            projected.push_str(if pane == 0 {
                &block.ours
            } else {
                &block.theirs
            });
            end = block.range.end;
        }
        projected.push_str(&result[end..]);
        let diff = TextDiff::configure()
            .timeout(Duration::from_millis(25))
            .diff_lines(projected.as_str(), side);
        for (location, offset) in locations.iter_mut().zip(starts) {
            let row = line_at(&projected, offset);
            let mapped = diff
                .ops()
                .iter()
                .find_map(|op| {
                    let old = op.old_range();
                    let new = op.new_range();
                    old.contains(&row)
                        .then(|| new.start + (row - old.start).min(new.len().saturating_sub(1)))
                })
                .unwrap_or_else(|| side.lines().count());
            // Empty sides and deletions at EOF still get a clickable anchor.
            location[pane] = mapped.min(side.bytes().filter(|b| *b == b'\n').count());
        }
    }
    locations
}

fn line_at(text: &str, offset: usize) -> usize {
    text[..offset].bytes().filter(|b| *b == b'\n').count()
}

fn changed_lines(before: &str, after: &str) -> (BTreeMap<usize, Color>, BTreeMap<usize, Color>) {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(25))
        .diff_lines(before, after);
    let (mut removed, mut added) = (BTreeMap::new(), BTreeMap::new());
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Delete => {
                removed.insert(change.old_index().unwrap(), Color::Deleted);
            }
            ChangeTag::Insert => {
                added.insert(change.new_index().unwrap(), Color::Added);
            }
            ChangeTag::Equal => {}
        }
    }
    (removed, added)
}

#[cfg(test)]
mod tests {
    use super::{Color, changed_lines, conflict_locations};
    #[test]
    fn maps_repeated_conflicts_through_edits_and_accepted_blocks() {
        let ours = "start\nold\nbetween\nold\nend\n";
        let theirs = "incoming-only\nstart\nnew\nbetween\nnew\nend\n";
        let block = "<<<<<<< HEAD\nold\n=======\nnew\n>>>>>>> incoming\n";
        let result = format!("incoming-only\nstart\n{block}between\n{block}end\n");
        assert_eq!(
            conflict_locations(ours, &result, theirs, 7),
            [[1, 2, 2], [3, 8, 4]]
        );
        let edited = result.replacen(block, "new\nmanual edit\n", 1);
        assert_eq!(conflict_locations(ours, &edited, theirs, 7), [[3, 5, 4]]);
        assert!(conflict_locations(ours, theirs, theirs, 7).is_empty());
    }

    #[test]
    fn maps_empty_sides_eof_and_custom_diff3_markers() {
        let result = "same\r\n<<<<<<<<< HEAD\r\n||||||||| base\r\nbase\r\n=========\r\n한글\r\n>>>>>>>>> incoming";
        assert_eq!(
            conflict_locations("same\r\n", result, "same\r\n한글", 9),
            [[1, 1, 1]]
        );
        let empty = "<<<<<<< HEAD\n=======\nnew\n>>>>>>> incoming\n";
        assert_eq!(conflict_locations("", empty, "new\n", 7), [[0, 0, 0]]);
        let deleted = "same\n<<<<<<< HEAD\nold\n=======\n>>>>>>> incoming\n";
        assert_eq!(
            conflict_locations("same\nold\n", deleted, "same\n", 7),
            [[1, 1, 1]]
        );
    }

    #[test]
    fn only_changed_lines_get_added_or_deleted_colors() {
        let (old, new) = changed_lines("same\nold 한글\nend\n", "same\nnew 한글\nextra\nend\n");
        assert_eq!(old.into_iter().collect::<Vec<_>>(), [(1, Color::Deleted)]);
        assert_eq!(
            new.into_iter().collect::<Vec<_>>(),
            [(1, Color::Added), (2, Color::Added)]
        );
        assert!(changed_lines("same\n", "same\n").0.is_empty());
    }
}
