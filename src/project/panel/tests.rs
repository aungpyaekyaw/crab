use super::{ProjectPanel, read_directory};
use gpui_kit::{
    AppContext, TestAppContext,
    base::Root,
    test::{TestQueryExt, TestWindowExt},
};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[gpui_kit::test]
fn open_directory_lists_entries_and_preserves_project_on_cancel_or_error(cx: &mut TestAppContext) {
    let directory = std::env::temp_dir().join(format!(
        "tiny-editor-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    fs::create_dir(&directory).unwrap();
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(directory.join("z.rs"), "").unwrap();
    fs::write(directory.join("a.rs"), "").unwrap();
    fs::write(directory.join(".hidden"), "").unwrap();
    fs::write(directory.join("src/nested.rs"), "").unwrap();
    assert!(read_directory(&directory.join("src/nested.rs")).is_err());

    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let panel = cx.new(|_| ProjectPanel::default());
        view = Some(panel.clone());
        Root::new(panel, window, cx)
    });
    let view = view.unwrap();

    for selection in [
        Some(directory.clone()),
        None,
        Some(directory.join("missing")),
        Some(directory.join("src")),
    ] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            view.update(cx, |panel, cx| panel.open_directory(cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories);
            assert!(!options.files);
            assert!(!options.multiple);
            selection.clone().map(|path| vec![path])
        });
        cx.run_until_parked();
        view.read_with(cx, |panel, _| {
            assert!(!panel.loading);
            let replaced = selection == Some(directory.join("src"));
            let expected_directory: PathBuf = if replaced {
                directory.join("src")
            } else {
                directory.clone()
            };
            assert_eq!(panel.directory.as_ref(), Some(&expected_directory));
            let names: Vec<_> = panel
                .entries
                .iter()
                .map(|entry| entry.name.to_str().unwrap())
                .collect();
            assert_eq!(
                names,
                if replaced {
                    vec!["nested.rs"]
                } else {
                    vec!["src", ".hidden", "a.rs", "z.rs"]
                }
            );
            assert_eq!(
                panel.error.is_some(),
                selection == Some(directory.join("missing"))
            );
        });
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let panel = view.read(cx);
            for entry in &panel.entries {
                assert!(window.find_by_label(entry.name.to_str().unwrap()).visible());
            }
        })
        .unwrap();
    }

    fs::remove_file(directory.join("src/nested.rs")).unwrap();
    assert!(read_directory(&directory.join("src")).unwrap().is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[gpui_kit::test]
fn merge_refresh_lists_new_files_without_switching_projects(cx: &mut TestAppContext) {
    let directory = crate::test_support::TestDirectory::new();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let panel = cx.new(|_| ProjectPanel::default());
        panel.update(cx, |panel, cx| {
            panel.set_entries(directory.0.clone(), vec![], cx)
        });
        view = Some(panel.clone());
        Root::new(panel, window, cx)
    });
    let view = view.unwrap();
    fs::write(directory.0.join("from-merge.txt"), "merged").unwrap();
    view.update(cx, |panel, cx| {
        panel.refresh_after_merge(&directory.0.canonicalize().unwrap(), cx)
    });
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("from-merge.txt").visible());
        assert_eq!(view.read(cx).directory.as_ref(), Some(&directory.0));
    })
    .unwrap();
}
