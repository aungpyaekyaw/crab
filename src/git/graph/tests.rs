use super::layout;
use crate::git::history::Commit;

fn commit(id: &str, parents: &[&str]) -> Commit {
    Commit {
        id: id.into(),
        parents: parents.iter().map(|id| (*id).into()).collect(),
        author: String::new(),
        date: String::new(),
        refs: String::new(),
        message: id.into(),
    }
}

#[test]
fn draws_split_merge_and_root_without_spurious_connections() {
    let (rows, width) = layout(&[
        commit("merge", &["main", "feature"]),
        commit("main", &["root"]),
        commit("feature", &["root"]),
        commit("root", &[]),
        commit("unrelated", &[]),
    ]);
    assert_eq!(width, 2);
    assert_eq!(
        rows.iter().map(|row| row.lane).collect::<Vec<_>>(),
        [0, 0, 1, 0, 0]
    );
    assert_eq!(rows[0].edges.len(), 2);
    assert!(
        rows[0]
            .edges
            .iter()
            .any(|edge| edge.from == (0, 0.5) && edge.to == (1, 1.))
    );
    assert!(
        rows[2]
            .edges
            .iter()
            .any(|edge| edge.from == (1, 0.5) && edge.to == (0, 1.))
    );
    assert_eq!(rows[3].edges.len(), 1);
    assert_eq!(rows[3].edges[0].to, (0, 0.5));
    assert!(
        rows[4].edges.is_empty(),
        "reused lanes must not connect unrelated roots"
    );
    for pair in rows.windows(2) {
        for edge in pair[0].edges.iter().filter(|edge| edge.to.1 == 1.) {
            assert!(
                pair[1]
                    .edges
                    .iter()
                    .any(|next| next.from == (edge.to.0, 0.) && next.color == edge.color)
            );
        }
    }
}

#[test]
fn omits_off_page_parents_and_keeps_visible_octopus_branches() {
    let (rows, width) = layout(&[
        commit("merge", &["a", "outside", "b", "c"]),
        commit("a", &["older"]),
        commit("b", &[]),
        commit("c", &[]),
    ]);
    assert_eq!(width, 3);
    assert_eq!(rows[0].edges.len(), 3);
    assert_eq!(
        rows[1].edges.iter().filter(|edge| edge.to.1 == 1.).count(),
        2
    );
    let (rows, width) = layout(&[
        commit("merge", &["outside", "a", "also-outside"]),
        commit("a", &["older"]),
    ]);
    assert_eq!(width, 1);
    assert_eq!(rows[0].edges.len(), 1);
    assert_eq!(rows[1].edges.len(), 1);
    assert!(layout(&[]).0.is_empty());
}

#[test]
fn cuts_only_long_connections_and_preserves_commit_endpoints() {
    let mut commits = vec![commit("tip", &["root", "outside"])];
    for _ in 0..10 {
        commits.push(commit("unrelated", &[]));
    }
    commits.push(commit("root", &[]));
    let (mut rows, _) = layout(&commits);
    let first = rows[0].edges.len();
    super::cut_long_edges(&mut rows);
    assert_eq!(rows[0].edges.len(), first);
    assert!(rows[1].edges.iter().all(|e| e.to.1 == 0.35));
    assert!(rows[5].edges.is_empty());
    assert!(rows[10].edges.iter().any(|e| e.from.1 == 0.65));
    assert!(rows[11].edges.iter().any(|e| e.to.1 == 0.5));

    let (mut short, _) = layout(&[
        commit("tip", &["root"]),
        commit("other", &[]),
        commit("root", &[]),
    ]);
    super::cut_long_edges(&mut short);
    assert_eq!(short[1].edges[0].from.1, 0.);
    assert_eq!(short[1].edges[0].to.1, 1.);
}

#[test]
fn hidden_long_edges_reuse_lanes_without_breaking_visible_connections() {
    let mut commits = Vec::new();
    for prefix in ["tip", "root"] {
        for index in 0..8 {
            let id = format!("{prefix}-{index}");
            let parent = format!("root-{index}");
            let parent_ref = parent.as_str();
            commits.push(commit(
                &id,
                if prefix == "tip" {
                    std::slice::from_ref(&parent_ref)
                } else {
                    &[]
                },
            ));
            for gap in 0..10 {
                commits.push(commit(&format!("{id}-gap-{gap}"), &[]));
            }
        }
    }
    let (mut rows, full_width) = layout(&commits);
    let colors: Vec<_> = rows.iter().map(|row| row.color).collect();
    let compact_width = super::cut_long_edges(&mut rows);
    assert!(full_width >= 8);
    assert_eq!(compact_width, 2);
    assert_eq!(colors, rows.iter().map(|row| row.color).collect::<Vec<_>>());
    for row in &rows {
        assert!(row.lane < compact_width);
        assert!(
            row.edges
                .iter()
                .all(|edge| edge.from.0 < compact_width && edge.to.0 < compact_width)
        );
    }
    for pair in rows.windows(2) {
        for edge in pair[0].edges.iter().filter(|edge| edge.to.1 == 1.) {
            assert!(
                pair[1]
                    .edges
                    .iter()
                    .any(|next| next.from == (edge.to.0, 0.) && next.color == edge.color)
            );
        }
        for edge in pair[1].edges.iter().filter(|edge| edge.from.1 == 0.) {
            assert!(
                pair[0].edges.iter().any(
                    |previous| previous.to == (edge.from.0, 1.) && previous.color == edge.color
                )
            );
        }
    }
    assert_eq!(layout(&commits).1, full_width);
}
