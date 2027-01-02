use super::{
    calculators::{Cron, Subnet},
    network::{Request, diagnostic_args},
};
use time::{Date, Month, Time};

#[test]
fn toolbox_subnet_calculator_reports_bounds_and_splits() {
    let subnet = Subnet::parse("192.168.1.92/255.255.255.0").unwrap();
    let result = subnet.describe("192.168.2.1", "/26").unwrap();
    for expected in [
        "192.168.1.0/24",
        "192.168.1.1",
        "192.168.1.254",
        "192.168.1.255",
        "Usable hosts  254",
        "192.168.2.1 is outside",
        "192.168.1.192/26",
    ] {
        assert!(result.contains(expected), "{result}");
    }
    let link = Subnet::parse("192.0.2.0/31")
        .unwrap()
        .describe("192.0.2.1", "")
        .unwrap();
    assert!(link.contains("Usable hosts  2"));
    assert!(link.contains("192.0.2.1 is inside"));
    assert!(Subnet::parse("192.0.2.1/33").is_err());
    assert!(Subnet::parse("192.0.2.1/255.0.255.0").is_err());
    assert!(
        Subnet::parse("192.0.2.1/0")
            .unwrap()
            .describe("", "32")
            .is_err()
    );
}

#[test]
fn toolbox_cron_previews_valid_dates_and_day_matching() {
    let after = Date::from_calendar_date(2025, Month::January, 31)
        .unwrap()
        .with_time(Time::from_hms(0, 0, 0).unwrap())
        .assume_utc();
    let next = Cron::parse("0 9 29 2 *").unwrap().unwrap().next(after, 1);
    assert_eq!(
        next[0].date(),
        Date::from_calendar_date(2028, Month::February, 29).unwrap()
    );
    let next = Cron::parse("0 3 1 * 7").unwrap().unwrap().next(after, 2);
    assert_eq!(next[0].day(), 1);
    assert_eq!(next[1].day(), 2);
    assert!(Cron::parse("@reboot").unwrap().is_none());
    assert!(Cron::parse("*/0 * * * *").is_err());
    assert!(Cron::parse("0 25 * * *").is_err());
}

#[test]
fn toolbox_diagnostics_accept_only_one_host_argument() {
    assert_eq!(
        diagnostic_args("example.test", false).unwrap(),
        ["-n", "4", "-w", "1500", "example.test"]
    );
    assert_eq!(diagnostic_args("::1", true).unwrap().last().unwrap(), "::1");
    for input in [
        "-n",
        "host & echo hi",
        "host\n-other",
        "http://example.test",
        "host.other/24",
    ] {
        assert!(diagnostic_args(input, false).is_err(), "{input}");
    }
}

#[test]
fn toolbox_http_request_restricts_protocol_and_quotes_user_data() {
    let request = Request::new(
        "POST",
        "https://example.test/resource",
        "Content-Type: application/json",
        "@file\n\"quoted\"",
        false,
    )
    .unwrap();
    let config = request.config();
    assert!(config.contains("proto = \"=http,https\""));
    assert!(config.contains(r#"data-raw = "@file\n\"quoted\"""#));
    let redirect = Request::new("GET", "https://example.test", "", "", true)
        .unwrap()
        .config();
    assert!(redirect.contains("proto-redir = \"=https\""));
    assert!(Request::new("GET", "https://example.test", "X-Api-Key: test", "", true).is_err());
    assert!(Request::new("GET", "file:///tmp/test", "", "", false).is_err());
    assert!(Request::new("GET", "https://user:secret@example.test", "", "", false).is_err());
    assert!(
        Request::new(
            "GET",
            "https://example.test",
            "Invalid Header: test",
            "",
            false
        )
        .is_err()
    );
}

#[test]
fn toolbox_cron_requires_exactly_five_fields_or_reboot() {
    assert!(Cron::parse("  @reboot  ").unwrap().is_none());
    assert!(Cron::parse("  0\t12  *   *  1  ").unwrap().is_some());
    for invalid in ["", "* * * *", "* * * * * *", "@reboot extra"] {
        assert!(Cron::parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn toolbox_request_config_escapes_each_value_once_and_preserves_header_order() {
    let request = Request::new(
        "POST",
        "https://example.test/test",
        "X-First: one\nX-Second: two",
        "界\\path\t\"quoted\"\r\nnext",
        false,
    )
    .unwrap();
    let config = request.config();
    let options: Vec<_> = config
        .lines()
        .filter(|line| line.starts_with("header = ") || line.starts_with("data-raw = "))
        .collect();
    assert_eq!(
        options,
        [
            r#"header = "X-First: one""#,
            r#"header = "X-Second: two""#,
            r#"data-raw = "界\\path\t\"quoted\"\r\nnext""#,
        ]
    );
}

#[test]
#[ignore = "requires Windows ICMP access for ping and tracert"]
fn toolbox_windows_diagnostics_return_loopback_output() -> anyhow::Result<()> {
    for trace in [false, true] {
        let output = super::network::diagnostic("127.0.0.1", trace, None)?;
        assert!(output.contains("127.0.0.1"), "{output}");
    }
    Ok(())
}

#[test]
fn toolbox_http_request_returns_loopback_response() -> anyhow::Result<()> {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let url = format!("http://{}/relay-fixture", listener.local_addr()?);
    let server = std::thread::spawn(move || -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error.into()),
            }
        };
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut request = BufReader::new(&mut socket);
        let mut line = String::new();
        request.read_line(&mut line)?;
        assert_eq!(line.trim_end(), "GET /relay-fixture HTTP/1.1");
        loop {
            line.clear();
            if request.read_line(&mut line)? == 0 || line == "\r\n" {
                break;
            }
        }
        socket.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\nrelay fixture",
        )?;
        Ok(())
    });
    let response = super::network::Request::new("GET", &url, "", "", false)?.send(None);
    server.join().expect("HTTP fixture panicked")?;
    let response = response?;
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.ends_with("relay fixture"));
    Ok(())
}

#[test]
fn utility_cancel_and_timeout_stop_a_stalled_process() -> anyhow::Result<()> {
    use super::network::{capture_with_timeout, system_command};
    use std::time::{Duration, Instant};
    let sleeper = || -> anyhow::Result<_> {
        let mut child = system_command(r"WindowsPowerShell\v1.0\powershell.exe")?;
        child.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ]);
        Ok(child)
    };
    let start = Instant::now();
    let timeout =
        capture_with_timeout(sleeper()?, None, None, Duration::from_millis(150)).unwrap_err();
    assert!(timeout.to_string().contains("timed out"), "{timeout}");
    let (cancel, signal) = tokio::sync::oneshot::channel();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        let _ = cancel.send(());
    });
    let cancelled = capture_with_timeout(
        sleeper()?,
        Some(&"x".repeat(128 * 1024)),
        Some(signal),
        Duration::from_secs(10),
    )
    .unwrap_err();
    worker.join().unwrap();
    assert_eq!(cancelled.to_string(), "Cancelled");
    assert!(start.elapsed() < Duration::from_secs(10));
    let mut next = system_command("cmd.exe")?;
    next.args(["/d", "/c", "echo ready"]);
    assert_eq!(super::network::capture(next, None, None)?.trim(), "ready");
    Ok(())
}
