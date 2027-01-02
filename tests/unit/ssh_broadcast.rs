use super::{Row, prepare_rows, valid_command};

#[test]
fn ssh_broadcast_reuses_rows_and_preserves_target_order() {
    let mut rows = Vec::with_capacity(16);
    rows.push(Row {
        label: "Previous session".into(),
        result: Some(("Done".into(), "Old output".into())),
    });
    let allocation = rows.as_ptr();
    let targets = [("same", 42), ("same", 7), ("other", 19)];
    let jobs = prepare_rows(
        &mut rows,
        targets.into_iter().map(|(name, id)| (name.to_owned(), id)),
    );
    assert_eq!(rows.as_ptr(), allocation);
    assert_eq!(rows.len(), targets.len());
    assert!(jobs.is_closed());
    for (index, (name, id)) in targets.into_iter().enumerate() {
        assert_eq!(jobs.try_recv().unwrap(), (index, id));
        assert_eq!(rows[index].label, name);
        assert!(rows[index].result.is_none());
    }
    assert!(jobs.is_empty());
    let next = prepare_rows(&mut rows, std::iter::once(("New session".to_owned(), 99)));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "New session");
    assert_eq!(next.try_recv().unwrap(), (0, 99));
    assert!(next.is_empty());
}

#[test]
fn ssh_broadcast_validation_limits_bytes_and_rejects_control_characters() {
    assert!(valid_command(&"a".repeat(1024)));
    assert!(!valid_command(&"a".repeat(1025)));
    assert!(!valid_command(&"界".repeat(342)));
    for invalid in ["", "   ", "echo a\necho b", "echo\0", "echo\tvalue"] {
        assert!(!valid_command(invalid));
    }
}

#[test]
fn ssh_broadcast_keeps_output_layout_while_filtering_controls() {
    let (status, output) = super::format_result(Ok(super::CommandOutput {
        stdout: b"one\r\n\t\0\xff".to_vec(),
        stderr: b"two\r\n\x1b".to_vec(),
        exit_status: Some(1),
        timed_out: false,
        truncated: true,
    }));
    assert_eq!(status.as_ref(), "Exit 1 - output capped");
    assert_eq!(output.as_ref(), "one\n\t\u{fffd}\n\nstderr\ntwo\n");
}
