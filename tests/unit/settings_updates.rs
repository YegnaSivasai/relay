use super::compare;
use serde_json::json;

#[test]
fn newer_release_links_to_the_matching_windows_download() {
    let release = json!({
        "tag_name": "v0.20.0",
        "assets": [
            {"name": "relay-windows-x64-v0.20.0.exe"},
            {"name": "relay-windows-arm64-v0.20.0.exe"}
        ]
    })
    .to_string();
    for architecture in ["x64", "ARM64"] {
        let update = compare(&release, "0.9.0", architecture).unwrap().unwrap();
        let arch = architecture.to_ascii_lowercase();
        assert!(update.direct_download);
        assert_eq!(
            update.url,
            format!(
                "https://github.com/yagnasivasai/relay/releases/download/v0.20.0/relay-windows-{arch}-v0.20.0.exe"
            )
        );
    }
    assert!(compare(&release, "0.20.0", "x64").unwrap().is_none());
    assert!(compare(&release, "0.21.0", "x64").unwrap().is_none());
}

#[test]
fn missing_asset_uses_release_page_and_invalid_release_reports_error() {
    let release = r#"{"tag_name":"v0.20.0","assets":[]}"#;
    let update = compare(release, "0.19.0", "x64").unwrap().unwrap();
    assert!(!update.direct_download);
    assert!(update.url.ends_with("/releases/tag/v0.20.0"));
    let invalid = r#"{"tag_name":"v0.20.0/other","assets":[]}"#;
    assert!(compare(invalid, "0.19.0", "x64").is_err());
}
