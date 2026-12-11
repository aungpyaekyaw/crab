use super::*;
use crate::test_support::TestDirectory;

fn run(root: &Path, operation: ProjectOperation) -> io::Result<Option<PathBuf>> {
    ProjectOperationRequested {
        root: root.to_owned(),
        operation,
    }
    .run()
}

#[test]
fn new_file_rejects_paths_and_collisions_without_truncating() {
    let root = TestDirectory::new();
    for name in [
        "",
        " ",
        ".",
        "..",
        "../escape",
        "nested/name",
        "nested\\name",
        "/absolute",
        "bad\0name",
    ] {
        assert!(new_file_path(&root.0, name).is_err(), "{name:?}");
    }
    let operation = ProjectOperation::NewFile {
        directory: root.0.clone(),
        name: "한글.txt".into(),
    };
    let created = run(&root.0, operation.clone()).unwrap().unwrap();
    assert_eq!(fs::read(&created).unwrap(), b"");
    fs::write(&created, "keep me").unwrap();
    assert!(run(&root.0, operation).is_err());
    assert_eq!(fs::read_to_string(&created).unwrap(), "keep me");
    let outside = TestDirectory::new();
    assert!(
        run(
            &root.0,
            ProjectOperation::NewFile {
                directory: outside.0.clone(),
                name: "escape.txt".into()
            }
        )
        .is_err()
    );
}

#[test]
fn paste_copies_nested_and_binary_files_but_never_overwrites_or_recurses_into_itself() {
    let root = TestDirectory::new();
    let source = TestDirectory::new();
    fs::create_dir_all(source.0.join("folder/nested")).unwrap();
    fs::write(source.0.join("folder/nested/data"), [0, 255, 12]).unwrap();
    fs::write(source.0.join("text.txt"), "original").unwrap();
    let operation = ProjectOperation::Paste {
        directory: root.0.clone(),
        sources: vec![source.0.join("folder"), source.0.join("text.txt")],
    };
    run(&root.0, operation.clone()).unwrap();
    assert_eq!(
        fs::read(root.0.join("folder/nested/data")).unwrap(),
        [0, 255, 12]
    );
    fs::write(root.0.join("text.txt"), "keep").unwrap();
    assert!(run(&root.0, operation).is_err());
    assert!(
        run(
            &root.0,
            ProjectOperation::Paste {
                directory: root.0.clone(),
                sources: vec![source.0.join("text.txt")]
            }
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(root.0.join("text.txt")).unwrap(), "keep");
    assert_eq!(
        fs::read_to_string(source.0.join("text.txt")).unwrap(),
        "original"
    );
    assert!(
        run(
            &root.0,
            ProjectOperation::Paste {
                directory: root.0.join("folder/nested"),
                sources: vec![root.0.join("folder")]
            }
        )
        .is_err()
    );
}

#[test]
fn delete_removes_files_and_folders_but_rejects_root_and_outside_paths() {
    let root = TestDirectory::new();
    let outside = TestDirectory::new();
    fs::create_dir_all(root.0.join("folder/nested")).unwrap();
    fs::write(root.0.join("folder/nested/file"), "delete").unwrap();
    fs::write(root.0.join("file"), "delete").unwrap();
    fs::write(outside.0.join("keep"), "keep").unwrap();
    assert!(run(&root.0, ProjectOperation::Delete(root.0.clone())).is_err());
    assert!(run(&root.0, ProjectOperation::Delete(outside.0.join("keep"))).is_err());
    for path in [root.0.join("file"), root.0.join("folder")] {
        run(&root.0, ProjectOperation::Delete(path.clone())).unwrap();
        assert!(!path.exists());
    }
    assert!(outside.0.join("keep").exists());
}

#[cfg(unix)]
#[test]
fn symbolic_links_do_not_overwrite_or_modify_external_targets() {
    use std::os::unix::fs::symlink;
    let root = TestDirectory::new();
    let outside = TestDirectory::new();
    fs::write(outside.0.join("keep"), "keep").unwrap();
    symlink(&outside.0, root.0.join("link")).unwrap();
    assert!(
        run(
            &root.0,
            ProjectOperation::NewFile {
                directory: root.0.join("link"),
                name: "escape".into()
            }
        )
        .is_err()
    );
    assert!(run(&root.0, ProjectOperation::Delete(root.0.join("link/keep"))).is_err());
    run(&root.0, ProjectOperation::Delete(root.0.join("link"))).unwrap();
    assert!(outside.0.join("keep").exists());
    symlink(outside.0.join("missing"), root.0.join("dangling")).unwrap();
    assert!(new_file_path(&root.0, "dangling").is_err());
    assert!(
        run(
            &root.0,
            ProjectOperation::Paste {
                directory: root.0.clone(),
                sources: vec![root.0.join("dangling")]
            }
        )
        .is_err()
    );
}
