use super::*;
use crate::test_support::TestDirectory;
use std::{fs, process::Command};

#[test]
fn folder_roles_inherit_and_exclusions_override_nested_source_and_test_names() {
    let colors = TreeColors::default();
    for (path, role) in [
        ("src/components", FolderRole::Source),
        ("tests/unit", FolderRole::Test),
        ("src/assets/images", FolderRole::Resource),
        ("public/images", FolderRole::Resource),
        ("node_modules/package/src", FolderRole::Excluded),
        ("node_module/package/tests", FolderRole::Excluded),
        (".git/objects", FolderRole::Excluded),
        ("src/dist/assets", FolderRole::Excluded),
        ("target/debug/build", FolderRole::Excluded),
    ] {
        assert_eq!(
            colors.decoration(Path::new(path), true),
            (Some(role.color()), Some(role.color())),
            "{path}"
        );
    }
    assert_eq!(
        colors.decoration(Path::new("docs"), true),
        (Some(FolderRole::Normal.color()), None)
    );
    assert_eq!(
        colors.decoration(Path::new("src/test.txt"), false),
        (None, None)
    );
    assert_eq!(colors.decoration(Path::new("src"), false), (None, None));
}

#[test]
fn git_colors_cover_nested_changes_ignored_paths_renames_and_refresh() {
    let directory = TestDirectory::new();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&directory.0)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.test",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    git(&["init", "--initial-branch=main", "--template="]);
    fs::create_dir_all(directory.0.join("src/nested")).unwrap();
    fs::create_dir_all(directory.0.join("src/old")).unwrap();
    fs::write(directory.0.join("src/nested/tracked.txt"), "before").unwrap();
    fs::write(directory.0.join("src/old/rename.txt"), "rename me").unwrap();
    fs::write(directory.0.join(".gitignore"), "scratch/\n*.log\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "Initial"]);
    fs::write(directory.0.join("src/nested/tracked.txt"), "after").unwrap();
    fs::write(directory.0.join("src/new 한글.txt"), "new").unwrap();
    fs::write(directory.0.join("src/added.txt"), "added").unwrap();
    git(&["add", "src/added.txt"]);
    fs::write(directory.0.join("src/added.txt"), "added and modified").unwrap();
    git(&["mv", "src/old/rename.txt", "src/renamed.txt"]);
    fs::create_dir_all(directory.0.join("scratch/src")).unwrap();
    fs::write(directory.0.join("scratch/src/ignored.txt"), "ignored").unwrap();
    fs::write(directory.0.join("debug.log"), "ignored").unwrap();
    let before = git(&["status", "--porcelain=v1", "-z", "--ignored"]);
    let colors = TreeColors::read(&directory.0);
    for (path, status) in [
        ("src/nested/tracked.txt", FileStatus::Modified),
        ("src/new 한글.txt", FileStatus::Untracked),
        ("src/added.txt", FileStatus::Added),
        ("src/renamed.txt", FileStatus::Renamed),
        ("scratch/src/ignored.txt", FileStatus::Ignored),
        ("debug.log", FileStatus::Ignored),
    ] {
        assert_eq!(
            colors.decoration(Path::new(path), false).1,
            Some(status.color()),
            "{path}"
        );
    }
    assert_eq!(
        colors.decoration(Path::new("src"), true).1,
        Some(FileStatus::ChangedDescendants.color())
    );
    assert_eq!(
        colors.decoration(Path::new("scratch/src"), true),
        (
            Some(FolderRole::Excluded.color()),
            Some(FolderRole::Excluded.color())
        )
    );
    let nested = TreeColors::read(&directory.0.join("src"));
    assert_eq!(
        nested.decoration(Path::new("old"), true).1,
        Some(FileStatus::ChangedDescendants.color())
    );
    let ignored = TreeColors::read(&directory.0.join("scratch"));
    assert_eq!(
        ignored.decoration(Path::new("src"), true).0,
        Some(FolderRole::Excluded.color())
    );
    assert_eq!(
        nested.decoration(Path::new("nested/tracked.txt"), false).1,
        Some(FileStatus::Modified.color())
    );
    assert_eq!(
        git(&["status", "--porcelain=v1", "-z", "--ignored"]),
        before
    );

    git(&["add", "."]);
    git(&["commit", "-m", "Changes"]);
    let colors = TreeColors::read(&directory.0);
    assert_eq!(
        colors
            .decoration(Path::new("src/nested/tracked.txt"), false)
            .1,
        None
    );
    assert_eq!(
        colors.decoration(Path::new("src"), true).1,
        Some(FolderRole::Source.color())
    );
}
