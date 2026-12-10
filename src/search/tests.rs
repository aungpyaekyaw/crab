use super::{DoubleShift, data};
use crate::test_support::TestDirectory;
use gpui_kit::Modifiers;
use std::fs;

#[test]
fn project_search_includes_hidden_ignored_and_nested_paths_without_an_eight_result_limit() {
    let directory = TestDirectory::new();
    for folder in [
        "src/test",
        "packages/app/src/test",
        ".git/objects",
        "node_modules/pkg",
    ] {
        fs::create_dir_all(directory.0.join(folder)).unwrap();
    }
    fs::write(directory.0.join("src/test/example.ts"), "test").unwrap();
    fs::write(directory.0.join("packages/app/src/test/example.ts"), "test").unwrap();
    fs::write(directory.0.join(".gitignore"), "node_modules/").unwrap();
    for i in 0..12 {
        fs::write(
            directory.0.join(format!("node_modules/pkg/test-{i}.ts")),
            "test",
        )
        .unwrap();
    }
    let (entries, unreadable) = smol::block_on(data::index(&directory.0));
    assert_eq!(unreadable, 0);
    assert!(
        entries
            .iter()
            .any(|entry| entry.path == std::path::Path::new(".git/objects") && entry.folder)
    );
    assert_eq!(data::matches(&directory.0, &entries, "test-").0.len(), 12);
    let (results, line) = data::matches(&directory.0, &entries, "/src/test/example.ts:54");
    assert_eq!(line, Some(54));
    assert_eq!(results.len(), 2);
    assert_eq!(
        entries[results[0]].path,
        std::path::Path::new("src/test/example.ts")
    );
    assert_eq!(
        data::matches(&directory.0, &entries, "EXAMPLE.ts").0.len(),
        2
    );
    let absolute = format!("{}:54", directory.0.join("src/test/example.ts").display());
    assert_eq!(
        data::matches(&directory.0, &entries, &absolute),
        (results, line)
    );
    assert_eq!(data::query_parts(&directory.0, "example.ts:0").1, None);
    assert!(
        data::matches(&directory.0, &entries, "no-such-file")
            .0
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn indexing_lists_symlinks_without_following_cycles_or_external_directories() {
    let directory = TestDirectory::new();
    let outside = TestDirectory::new();
    fs::write(outside.0.join("outside.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(&directory.0, directory.0.join("loop")).unwrap();
    std::os::unix::fs::symlink(&outside.0, directory.0.join("outside")).unwrap();
    let (entries, errors) = smol::block_on(data::index(&directory.0));
    assert_eq!(errors, 0);
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| entry.folder));
}

#[test]
fn double_shift_requires_two_quick_unmodified_taps() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let mut shortcut = DoubleShift::default();
    assert!(!shortcut.update(shift, start));
    assert!(!shortcut.update(Modifiers::default(), start + Duration::from_millis(50)));
    assert!(!shortcut.update(shift, start + Duration::from_millis(100)));
    assert!(shortcut.update(Modifiers::default(), start + Duration::from_millis(150)));
    assert!(!shortcut.update(shift, start + Duration::from_millis(200)));
    shortcut.reset(); // A shifted character must cancel the gesture.
    assert!(!shortcut.update(Modifiers::default(), start + Duration::from_millis(250)));
    assert!(!shortcut.update(shift, start + Duration::from_millis(300)));
    assert!(!shortcut.update(Modifiers::default(), start + Duration::from_millis(900)));
    assert!(!shortcut.update(
        Modifiers {
            control: true,
            ..shift
        },
        start + Duration::from_millis(950)
    ));
    assert!(!shortcut.update(Modifiers::default(), start + Duration::from_millis(1000)));
}
