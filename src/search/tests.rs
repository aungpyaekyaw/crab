use super::{DoubleShift, data};
use crate::test_support::TestDirectory;
use gpui_kit::Modifiers;
use std::fs;

fn matches(root: &std::path::Path, entries: &[data::Entry], query: &str) -> Vec<data::Match> {
    smol::block_on(data::matches(root, entries, query))
}

#[test]
fn project_search_includes_dotfiles_ignored_and_nested_paths_without_an_eight_result_limit() {
    let directory = TestDirectory::new();
    for folder in ["src/test", "packages/app/src/test", "generated"] {
        fs::create_dir_all(directory.0.join(folder)).unwrap();
    }
    fs::write(directory.0.join("src/test/example.ts"), "test").unwrap();
    fs::write(directory.0.join("packages/app/src/test/example.ts"), "test").unwrap();
    fs::write(directory.0.join(".gitignore"), "generated/").unwrap();
    for i in 0..12 {
        fs::write(directory.0.join(format!("generated/test-{i}.ts")), "test").unwrap();
    }
    let (entries, unreadable) = smol::block_on(data::index(&directory.0));
    assert_eq!(unreadable, 0);
    assert!(
        entries
            .iter()
            .any(|entry| entry.path == std::path::Path::new(".gitignore") && !entry.folder)
    );
    assert_eq!(matches(&directory.0, &entries, "test-").len(), 12);
    let results = matches(&directory.0, &entries, "/src/test/example.ts:54");
    assert!(results.iter().all(|result| result.line == Some(54)));
    assert_eq!(results.len(), 2);
    assert_eq!(
        entries[results[0].entry].path,
        std::path::Path::new("src/test/example.ts")
    );
    assert_eq!(matches(&directory.0, &entries, "EXAMPLE.ts").len(), 2);
    let absolute = format!("{}:54", directory.0.join("src/test/example.ts").display());
    assert_eq!(matches(&directory.0, &entries, &absolute), results);
    assert_eq!(data::query_parts(&directory.0, "example.ts:0").1, None);
    assert!(matches(&directory.0, &entries, "no-such-file").is_empty());
}

#[test]
fn project_search_excludes_hidden_and_node_modules_directories_at_every_depth() {
    let directory = TestDirectory::new();
    for folder in [
        ".git/objects",
        ".hidden",
        "node_modules/pkg",
        "src/.cache",
        "packages/app/node_modules/pkg",
    ] {
        fs::create_dir_all(directory.0.join(folder)).unwrap();
        fs::write(
            directory.0.join(folder).join("excluded.txt"),
            "excluded content",
        )
        .unwrap();
    }
    fs::create_dir_all(directory.0.join("src/node_modules_backup")).unwrap();
    fs::write(
        directory.0.join("src/node_modules_backup/visible.txt"),
        "visible content",
    )
    .unwrap();
    fs::write(directory.0.join("src/.env"), "visible content").unwrap();
    let (entries, unreadable) = smol::block_on(data::index(&directory.0));
    assert_eq!(unreadable, 0);
    assert!(
        entries
            .iter()
            .all(|entry| entry.path.components().all(|part| {
                let name = part.as_os_str().to_string_lossy();
                name != "node_modules" && (!name.starts_with('.') || name == ".env")
            }))
    );
    assert!(matches(&directory.0, &entries, "excluded").is_empty());
    assert_eq!(matches(&directory.0, &entries, "visible content").len(), 2);
}

#[test]
fn content_matches_follow_paths_and_include_the_first_matching_line() {
    let directory = TestDirectory::new();
    fs::create_dir(directory.0.join("src")).unwrap();
    fs::write(directory.0.join("needle.txt"), "needle").unwrap();
    let content_file = directory.0.join("src/other.txt");
    fs::write(
        &content_file,
        "unrelated\r\n  A NEEDLE in text  \r\nneedle again",
    )
    .unwrap();
    let (entries, _) = smol::block_on(data::index(&directory.0));
    let results = matches(&directory.0, &entries, "Needle");
    assert_eq!(results.len(), 2);
    assert_eq!(entries[results[0].entry].path.to_str(), Some("needle.txt"));
    assert_eq!(results[0].line, None);
    assert_eq!(results[0].preview, None);
    assert_eq!(
        entries[results[1].entry].path.to_str(),
        Some("src/other.txt")
    );
    assert_eq!(results[1].line, Some(2));
    assert_eq!(results[1].preview.as_deref(), Some("A NEEDLE in text"));
    assert!(
        matches(&directory.0, &entries, "")
            .iter()
            .all(|result| result.preview.is_none())
    );

    fs::write(&content_file, "changed").unwrap();
    assert_eq!(matches(&directory.0, &entries, "needle").len(), 1);
    fs::remove_file(&content_file).unwrap();
    assert!(matches(&directory.0, &entries, "changed").is_empty());
}

#[test]
fn content_queries_preserve_slashes_backslashes_colons_and_unicode() {
    let directory = TestDirectory::new();
    fs::write(
        directory.0.join("text.txt"),
        "prefix\n/api/users\nC:\\Users\\name\nlocalhost:3000\nÜBER 世界",
    )
    .unwrap();
    let (entries, _) = smol::block_on(data::index(&directory.0));
    for (query, line) in [
        ("/api/users", 2),
        (r"C:\Users\name", 3),
        ("localhost:3000", 4),
        ("über 世界", 5),
    ] {
        let results = matches(&directory.0, &entries, query);
        assert_eq!(results.len(), 1, "{query}");
        assert_eq!(results[0].line, Some(line), "{query}");
    }
}

#[test]
fn content_search_skips_binary_and_large_files_but_keeps_name_matches() {
    let directory = TestDirectory::new();
    fs::write(directory.0.join("binary.dat"), b"needle\0binary").unwrap();
    fs::write(directory.0.join("invalid.dat"), b"needle\xff").unwrap();
    let mut large = vec![b' '; 1024 * 1024 + 1];
    large[..6].copy_from_slice(b"needle");
    fs::write(directory.0.join("large.txt"), &large).unwrap();
    let (entries, _) = smol::block_on(data::index(&directory.0));
    assert!(matches(&directory.0, &entries, "needle").is_empty());
    for query in ["binary.dat", "invalid.dat", "large.txt"] {
        assert_eq!(matches(&directory.0, &entries, query).len(), 1);
    }
    fs::write(directory.0.join("large.txt"), &large[..1024 * 1024]).unwrap();
    assert_eq!(matches(&directory.0, &entries, "needle").len(), 1);
}

#[cfg(unix)]
#[test]
fn content_search_skips_external_symlinks_and_non_regular_files() {
    let directory = TestDirectory::new();
    let outside = TestDirectory::new();
    fs::write(outside.0.join("secret.txt"), "needle").unwrap();
    std::os::unix::fs::symlink(
        outside.0.join("secret.txt"),
        directory.0.join("external.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink("missing", directory.0.join("broken.txt")).unwrap();
    std::os::unix::fs::symlink("/dev/null", directory.0.join("device")).unwrap();
    let (entries, _) = smol::block_on(data::index(&directory.0));
    assert!(matches(&directory.0, &entries, "needle").is_empty());
    fs::write(directory.0.join("local.txt"), "needle").unwrap();
    std::os::unix::fs::symlink("local.txt", directory.0.join("internal.txt")).unwrap();
    let (entries, _) = smol::block_on(data::index(&directory.0));
    assert_eq!(matches(&directory.0, &entries, "needle").len(), 2);
}

#[cfg(unix)]
#[test]
fn indexing_lists_symlinks_without_following_cycles_or_external_directories() {
    let directory = TestDirectory::new();
    let outside = TestDirectory::new();
    fs::write(outside.0.join("outside.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(&directory.0, directory.0.join("loop")).unwrap();
    std::os::unix::fs::symlink(&outside.0, directory.0.join("outside")).unwrap();
    std::os::unix::fs::symlink(&outside.0, directory.0.join(".hidden")).unwrap();
    std::os::unix::fs::symlink(&outside.0, directory.0.join("node_modules")).unwrap();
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
