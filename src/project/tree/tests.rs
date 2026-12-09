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
