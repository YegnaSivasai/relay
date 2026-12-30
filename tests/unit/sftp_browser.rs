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

#[test]
fn sftp_filter_narrows_results_and_restores_them_when_query_is_removed() {
    use super::DirectoryFilter;
    use crate::terminal_core::ssh::SftpEntry;
    let entries: Vec<_> = [
        "BUILD.LOG",
        "build-info",
        "report.log",
        "R\u{e9}sum\u{e9}.txt",
    ]
    .into_iter()
    .map(|name| SftpEntry {
        name: name.into(),
        path: None,
        directory: false,
        symlink: false,
        file: true,
        bytes: 0,
        permissions: None,
        modified: None,
    })
    .collect();
    let mut filter = DirectoryFilter::default();
    assert!(filter.update(&entries, "build".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[0, 1][..]));
    let indices = filter.matching.clone().unwrap();
    assert!(!filter.update(&entries, "build".into()));
    assert!(std::sync::Arc::ptr_eq(
        &indices,
        filter.matching.as_ref().unwrap()
    ));
    assert!(filter.update(&entries, "build.".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[0][..]));
    assert!(filter.update(&entries, "build.invalid".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[][..]));
    assert!(filter.update(&entries, "build".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[0, 1][..]));
    assert!(filter.update(&entries, "log".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[0, 2][..]));
    assert!(filter.update(&entries, "r\u{e9}sum\u{e9}".into()));
    assert_eq!(filter.matching.as_deref(), Some(&[3][..]));
    assert!(filter.update(&entries, String::new()));
    assert!(filter.matching.is_none());
}
