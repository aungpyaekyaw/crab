use super::TextFile;
use crate::test_support::TestDirectory;
use std::fs;

#[test]
fn saves_text_without_truncating_original_or_overwriting_external_changes() {
    let directory = TestDirectory::new();
    let path = directory.0.join("file.txt");
    fs::write(&path, "hello\r\nworld\r\n").unwrap();
    let mut file = TextFile::open(&path).unwrap();
    file.save("hello\r\nworld\r\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "hello\r\nworld\r\n");
    file.save("edited\r\n世界\r\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "edited\r\n世界\r\n");
    assert_eq!(file.text, "edited\r\n世界\r\n");
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);

    fs::write(&path, "external change").unwrap();
    assert!(file.save("my edits").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "external change");
    assert_eq!(file.text, "edited\r\n世界\r\n");
    fs::remove_file(&path).unwrap();
    assert!(file.save("my edits").is_err());
    assert!(!path.exists());
}

#[test]
fn rejects_binary_and_nonfiles_and_keeps_readonly_files_intact() {
    let directory = TestDirectory::new();
    let path = directory.0.join("file.txt");
    assert!(TextFile::open(&directory.0).is_err());
    assert!(TextFile::open(&path).is_err());
    for bytes in [vec![0xff, 0xfe], vec![b'a', 0, b'b']] {
        fs::write(&path, bytes).unwrap();
        assert!(TextFile::open(&path).is_err());
    }
    fs::write(&path, "original").unwrap();
    let mut file = TextFile::open(&path).unwrap();
    let original = fs::metadata(&path).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    assert!(file.save("edited").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    fs::set_permissions(&path, original).unwrap();
}

#[cfg(unix)]
#[test]
fn preserves_symlinks_and_file_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let directory = TestDirectory::new();
    let target = directory.0.join("target.txt");
    let link = directory.0.join("link.txt");
    fs::write(&target, "original").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&target, &link).unwrap();
    let mut file = TextFile::open(&link).unwrap();
    file.save("edited").unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "edited");
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );
}
