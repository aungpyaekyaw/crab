use gpui_kit::{
    component::input::{
        EditorState, LineDecoration, LineDecorationCollection, LineDecorationProvider,
    },
    *,
};
use similar::{ChangeTag, TextDiff};
use std::{collections::BTreeMap, ops::Range, rc::Rc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Color {
    Added,
    Deleted,
}
struct Lines(BTreeMap<usize, Color>);
impl LineDecorationProvider for Lines {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        self.0
            .range(rows)
            .map(|(&row, color)| {
                LineDecoration::new(row).with_background(
                    rgb(match color {
                        Color::Added => 0x194b35,
                        Color::Deleted => 0x642c36,
                    })
                    .into(),
                )
            })
            .collect()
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
                input.create_line_decorations_collection(Rc::new(Lines(BTreeMap::new())), cx)
            })
        };
        Self {
            ours: create(ours),
            result: create(result),
            theirs: create(theirs),
        }
    }
    pub fn update(&self, ours: &str, result: &str, theirs: &str, marker_size: usize, cx: &mut App) {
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
        self.ours.set_provider(Rc::new(Lines(left)), cx);
        self.result.set_provider(Rc::new(Lines(middle)), cx);
        self.theirs.set_provider(Rc::new(Lines(right)), cx);
    }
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
    use super::{Color, changed_lines};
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
