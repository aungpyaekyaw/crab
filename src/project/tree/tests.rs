use super::{ProjectTree, read_directory};
use crate::test_support::TestDirectory;
use gpui_kit::{
    AppContext, MouseButton, TestAppContext,
    base::Root,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use std::fs;

#[gpui_kit::test]
fn folders_load_on_expansion_collapse_and_retry_read_errors(cx: &mut TestAppContext) {
    let directory = TestDirectory::new();
    fs::create_dir(directory.0.join("src")).unwrap();
    fs::create_dir(directory.0.join("empty")).unwrap();
    fs::write(directory.0.join("src/child.rs"), "nested").unwrap();
    let entries = read_directory(&directory.0).unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let tree = cx.new(|cx| ProjectTree::new(&directory.0, &entries, cx));
        view = Some(tree.clone());
        Root::new(tree, window, cx)
    });
    let view = view.unwrap();
    view.read_with(cx, |tree, _| assert_eq!(tree.nodes.len(), 2));
    let click = |label: &str, cx: &mut TestAppContext| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let point = window.find_by_label(label).bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    click("src", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("child.rs").visible());
        assert_eq!(window.find_by_label("src").expanded(), Some(true));
    })
    .unwrap();
    click("src", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("child.rs").is_none());
        assert_eq!(window.find_by_label("src").expanded(), Some(false));
    })
    .unwrap();
    fs::remove_dir(directory.0.join("empty")).unwrap();
    click("empty", cx);
    view.read_with(cx, |tree, _| assert!(tree.nodes[0].error.is_some()));
    fs::create_dir(directory.0.join("empty")).unwrap();
    click("empty", cx);
    click("empty", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label("Empty folder").visible());
    })
    .unwrap();
    view.read_with(cx, |tree, _| assert!(tree.nodes[0].error.is_none()));
}

#[gpui_kit::test]
fn keyboard_opens_same_named_files_using_their_full_paths(cx: &mut TestAppContext) {
    use super::super::FileSelected;
    use std::{cell::RefCell, rc::Rc};

    let directory = TestDirectory::new();
    for folder in ["alpha", "beta"] {
        fs::create_dir(directory.0.join(folder)).unwrap();
        fs::write(directory.0.join(folder).join("same.txt"), folder).unwrap();
    }
    let entries = read_directory(&directory.0).unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let tree = cx.new(|cx| ProjectTree::new(&directory.0, &entries, cx));
        view = Some(tree.clone());
        Root::new(tree, window, cx)
    });
    let view = view.unwrap();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let _subscription = view.update(cx, |_, cx| {
        let entity = cx.entity();
        let opened = opened.clone();
        cx.subscribe(&entity, move |_, _, event: &FileSelected, _| {
            opened.borrow_mut().push(event.0.clone())
        })
    });
    for folder in ["alpha", "beta"] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let point = window.find_by_label(folder).bounds().center();
            window.pointer_down(point, MouseButton::Left, cx);
            window.pointer_up(point, MouseButton::Left, cx);
            window.press("left", cx);
            window.press("right", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.press("down", cx);
            assert_eq!(
                view.read(cx)
                    .state
                    .read(cx)
                    .selected_item()
                    .unwrap()
                    .label
                    .as_ref(),
                "same.txt"
            );
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(
        *opened.borrow(),
        vec![
            directory.0.join("alpha/same.txt"),
            directory.0.join("beta/same.txt")
        ]
    );
    view.read_with(cx, |tree, _| assert_eq!(tree.nodes.len(), 4));
}

#[gpui_kit::test]
fn tree_rows_keep_icons_aligned_and_scroll_long_names(cx: &mut TestAppContext) {
    use gpui_kit::{ParentElement, Styled, div, px, size};

    let directory = TestDirectory::new();
    let folder = "a-folder-with-a-name-long-enough-to-need-truncation";
    let nested = "a-nested-file-with-a-name-long-enough-to-need-truncation.txt";
    let root_file = "z-root-file-with-a-name-long-enough-to-need-truncation.txt";
    fs::create_dir(directory.0.join(folder)).unwrap();
    fs::write(directory.0.join(folder).join(nested), "nested").unwrap();
    fs::write(directory.0.join(root_file), "root").unwrap();
    let entries = read_directory(&directory.0).unwrap();
    cx.update(gpui_kit::init);
    let handle = cx.add_window(|window, cx| {
        let tree = cx.new(|cx| ProjectTree::new(&directory.0, &entries, cx));
        let panel = cx.new(|_| TestPanel(tree));
        Root::new(panel, window, cx)
    });
    struct TestPanel(gpui_kit::Entity<ProjectTree>);
    impl gpui_kit::Render for TestPanel {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            div().w(px(240.)).h_full().child(self.0.clone())
        }
    }
    for viewport in [size(px(1000.), px(700.)), size(px(480.), px(320.))] {
        cx.simulate_window_resize(handle.into(), viewport);
        for expanded in [false, true] {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let row = window.find_by_label(folder);
                if row.expanded() != Some(expanded) {
                    let point = gpui_kit::point(px(80.), row.bounds().center().y);
                    window.pointer_down(point, MouseButton::Left, cx);
                    window.pointer_up(point, MouseButton::Left, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let names = if expanded {
                    vec![folder, nested, root_file]
                } else {
                    vec![folder, root_file]
                };
                let mut previous_bottom = px(0.);
                for (index, name) in names.iter().enumerate() {
                    let row = window.find_by_label(name).bounds();
                    let arrow = window.find(("tree-arrow", index)).bounds();
                    let icon = window.find(("tree-icon", index)).bounds();
                    let label = window.find(("tree-name", index)).bounds();
                    assert!(row.origin.y >= previous_bottom);
                    assert_eq!(row.size.height, px(28.));
                    assert_eq!(arrow.size, size(px(16.), px(16.)));
                    assert_eq!(icon.size, size(px(16.), px(16.)));
                    assert!(arrow.right() <= icon.origin.x);
                    assert!(icon.right() <= label.origin.x);
                    assert!(label.size.width > px(0.));
                    assert!(label.right() <= row.right());
                    assert!(row.right() > px(240.));
                    for bounds in [arrow, icon, label] {
                        assert!(
                            bounds.origin.y >= row.origin.y,
                            "{name}: content starts above row"
                        );
                        assert!(
                            bounds.bottom() <= row.bottom(),
                            "{name}: content spills into the next row"
                        );
                    }
                    let depth = usize::from(*name == nested);
                    assert_eq!(arrow.origin.x, px(8. + depth as f32 * 16.));
                    previous_bottom = row.bottom();
                }
            })
            .unwrap();
        }
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let before = window.find(("tree-name", 0usize)).bounds().left();
        window.scroll(
            "project-tree",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(-200.), px(0.))),
            cx,
        );
        window.render_frame(cx);
        assert!(window.find(("tree-name", 0usize)).bounds().left() < before);
    })
    .unwrap();
}

#[gpui_kit::test]
fn context_menus_offer_folder_and_file_actions_and_validate_new_filename(cx: &mut TestAppContext) {
    use crate::project::{ProjectOperation, ProjectOperationRequested};
    use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, component::WindowExt};
    use std::{cell::RefCell, rc::Rc};

    let directory = TestDirectory::new();
    fs::create_dir(directory.0.join("folder")).unwrap();
    fs::write(directory.0.join("file.txt"), "keep").unwrap();
    let entries = read_directory(&directory.0).unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let tree = cx.new(|cx| ProjectTree::new(&directory.0, &entries, cx));
        view = Some(tree.clone());
        Root::new(tree, window, cx)
    });
    let view = view.unwrap();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let _subscription = view.update(cx, |_, cx| {
        let requests = requests.clone();
        cx.subscribe(
            &cx.entity(),
            move |_, _, event: &ProjectOperationRequested, _| {
                requests.borrow_mut().push(event.clone())
            },
        )
    });
    let right_click = |label: &str, cx: &mut TestAppContext| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let point = window.find_by_label(label).bounds().center();
            window.pointer_down(point, MouseButton::Right, cx);
            window.pointer_up(point, MouseButton::Right, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    right_click("folder", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        for (index, label) in ["New File…", "Paste", "Delete", super::menu::REVEAL_LABEL]
            .iter()
            .enumerate()
        {
            assert_eq!(
                window.within("popup-menu").find(index).label(),
                Some(*label)
            );
        }
        assert_eq!(
            window.within("popup-menu").find(1usize).disabled(),
            Some(true)
        );
        window.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.find_by_label("Create").visible());
        assert!(window.find_by_label("Cancel").visible());
        window.input("../escape", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(requests.borrow().is_empty());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(
            window.find("new-file-error").value(),
            Some("Enter a filename without a directory path.")
        );
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        window.input("new.txt", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 1);
    assert!(
        matches!(&requests.borrow()[0].operation, ProjectOperation::NewFile { directory: path, name } if path == &directory.0.join("folder") && name == "new.txt")
    );

    cx.update(|cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                vec![directory.0.join("file.txt")].into(),
            ))],
        })
    });
    right_click("folder", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_ne!(
            window.within("popup-menu").find(1usize).disabled(),
            Some(true)
        );
        window.within("popup-menu").click(1usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        matches!(&requests.borrow()[1].operation, ProjectOperation::Paste { directory: path, sources } if path == &directory.0.join("folder") && sources == &vec![directory.0.join("file.txt")])
    );

    right_click("file.txt", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.within("popup-menu").find(0usize).label(),
            Some("Delete")
        );
        assert_eq!(
            window.within("popup-menu").find(1usize).label(),
            Some(super::menu::REVEAL_LABEL)
        );
        assert!(window.try_find_by_label("New File…").is_none());
        window.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(requests.borrow().len(), 2);
    assert_eq!(
        fs::read_to_string(directory.0.join("file.txt")).unwrap(),
        "keep"
    );

    right_click("folder", cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        matches!(&requests.borrow()[2].operation, ProjectOperation::Delete(path) if path == &directory.0.join("folder"))
    );
}
