use super::{name_matches_filter, permission_label};

#[test]
fn filename_filter_preserves_ascii_and_unicode_lowercasing() {
    let mut folded = String::new();
    assert!(name_matches_filter("BUILD.LOG", "build", &mut folded));
    assert!(!name_matches_filter("B", "build", &mut folded));
    assert!(name_matches_filter("Résumé.TXT", "résumé", &mut folded));
    assert!(name_matches_filter("ΟΣ", "ος", &mut folded));
    assert!(!name_matches_filter("notes.txt", "résumé", &mut folded));
}

#[test]
fn permission_labels_preserve_special_bits_and_ignore_file_type() {
    assert_eq!(permission_label(0o100644), "rw-r--r--");
    assert_eq!(permission_label(0o040755), "rwxr-xr-x");
    assert_eq!(permission_label(0o104755), "rwsr-xr-x");
    assert_eq!(permission_label(0o102640), "rw-r-S---");
    assert_eq!(permission_label(0o041777), "rwxrwxrwt");
}

#[test]
fn sftp_browser_row_actions_share_a_snapshot_across_refreshes() {
    let mut entry = crate::terminal_core::ssh::SftpEntry {
        name: "資料".into(),
        path: Some("/home/demo/資料".into()),
        directory: true,
        symlink: true,
        file: false,
        bytes: 0,
        permissions: None,
        modified: None,
    };
    let context = super::row_context("/home/demo", &entry).unwrap();
    let action = context.clone();
    entry.name.clear();
    entry.path = None;
    assert!(super::row_context("/home/demo", &entry).is_none());
    assert!(std::sync::Arc::ptr_eq(&context, &action));
    drop(context);
    assert_eq!(action.directory, "/home/demo");
    assert_eq!(action.path, "/home/demo/資料");
    assert_eq!(action.name, "資料");
    assert!(action.is_directory && action.is_symlink);
}
