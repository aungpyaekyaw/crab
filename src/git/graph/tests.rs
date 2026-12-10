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
fn supports_octopus_merges_and_parents_beyond_the_loaded_page() {
    let (rows, width) = layout(&[commit("merge", &["a", "b", "c"]), commit("a", &["older"])]);
    assert_eq!(width, 3);
    assert_eq!(rows[0].edges.len(), 3);
    assert_eq!(
        rows[1].edges.iter().filter(|edge| edge.to.1 == 1.).count(),
        3
    );
    assert!(layout(&[]).0.is_empty());
}
