use std::{fs::File, io::Read, path::Path};

pub(crate) fn read(path: &Path) -> anyhow::Result<String> {
    let file = File::open(path)?;
    anyhow::ensure!(file.metadata()?.is_file(), "Choose a regular text file.");
    let mut text = String::new();
    file.take(64_001).read_to_string(&mut text)?;
    anyhow::ensure!(text.len() <= 64_000, "Attachments are limited to 64 KB.");
    anyhow::ensure!(!text.contains('\0'), "This file contains binary data.");
    Ok(format!("File: {}\n{text}", path.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_text_and_rejects_large_binary_missing_and_directory_attachments() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("context.txt");
        assert!(super::read(&path).is_err());
        assert!(super::read(root.path()).is_err());
        for text in ["hello 🌍".as_bytes(), &vec![b'a'; 64_000]] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(
                super::read(&path).unwrap(),
                format!(
                    "File: {}\n{}",
                    path.display(),
                    String::from_utf8_lossy(text)
                )
            );
        }
        for bytes in [vec![b'a'; 64_001], vec![0], vec![0xff]] {
            std::fs::write(&path, bytes).unwrap();
            assert!(super::read(&path).is_err());
        }
    }
}
