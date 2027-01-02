use anyhow::{Context, Result, ensure};
use std::{
    io::Read,
    net::IpAddr,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::oneshot,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub(super) const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
const OUTPUT_LIMIT: u64 = 128 * 1024;

pub(super) fn diagnostic_args(host: &str, trace: bool) -> Result<Vec<String>> {
    let host = host.trim();
    let dns_name = !host.is_empty()
        && host.len() <= 253
        && host.trim_end_matches('.').split('.').all(|part| {
            let bytes = part.as_bytes();
            bytes.len() <= 63
                && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
                && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        });
    ensure!(
        host.parse::<IpAddr>().is_ok() || dns_name,
        "Enter one hostname or IP address"
    );
    let flags = if trace {
        ["-d", "-h", "12", "-w", "750"]
    } else {
        ["-n", "4", "-w", "1500", ""]
    };
    Ok(flags
        .into_iter()
        .filter(|flag| !flag.is_empty())
        .chain([host])
        .map(str::to_owned)
        .collect())
}

pub(super) fn diagnostic(
    host: &str,
    trace: bool,
    cancel: Option<oneshot::Receiver<()>>,
) -> Result<String> {
    let args = diagnostic_args(host, trace)?;
    let mut command = system_command(if trace { "tracert.exe" } else { "ping.exe" })?;
    command.args(args);
    capture(command, None, cancel)
}

pub(super) struct Request {
    method: String,
    url: String,
    headers: Vec<String>,
    body: String,
    redirects: bool,
}

impl Request {
    pub(super) fn new(
        method: &str,
        url: &str,
        headers: &str,
        body: &str,
        redirects: bool,
    ) -> Result<Self> {
        let url = url.trim();
        ensure!(METHODS.contains(&method), "Unsupported HTTP method");
        ensure!(
            url.len() <= 8 * 1024 && !url.chars().any(|ch| ch.is_whitespace() || ch.is_control()),
            "Invalid HTTP URL"
        );
        let authority = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .context("Enter an http:// or https:// URL")?;
        ensure!(
            !authority.is_empty() && !authority.contains(['@', '\\']),
            "Enter a host without embedded credentials"
        );
        ensure!(
            headers.len() + body.len() <= 64 * 1024,
            "Request headers and body exceed 64 KiB"
        );
        ensure!(
            !body.contains('\0'),
            "Request body contains a NUL character"
        );
        ensure!(
            !matches!(method, "GET" | "HEAD") || body.is_empty(),
            "{method} requests cannot have a body here"
        );
        let mut parsed = Vec::new();
        for line in headers
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            let (name, value) = line
                .split_once(':')
                .context("Enter headers as Name: value, one per line")?;
            ensure!(
                !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric()
                            || b"!#$%&'*+-.^_`|~".contains(&byte)),
                "Invalid HTTP header name"
            );
            ensure!(
                !value.chars().any(|ch| ch.is_control() && ch != '\t'),
                "Invalid HTTP header value"
            );
            parsed.push(format!("{name}: {}", value.trim()));
        }
        ensure!(
            !redirects || parsed.is_empty(),
            "Turn off redirects when sending custom headers"
        );
        Ok(Self {
            method: method.into(),
            url: url.into(),
            headers: parsed,
            body: body.into(),
            redirects,
        })
    }

    pub(super) fn config(&self) -> String {
        let mut config = String::from(
            "silent\nshow-error\ninclude\ngloboff\nmax-time = 20\nconnect-timeout = 5\nmax-filesize = 131072\nproto = \"=http,https\"\n",
        );
        if self.method == "HEAD" {
            config.push_str("head\n");
        } else {
            config.push_str("request = \"");
            config.push_str(&self.method);
            config.push_str("\"\n");
        }
        if self.redirects {
            config.push_str("location\nmax-redirs = 5\n");
            config.push_str(if self.url.starts_with("https://") {
                "proto-redir = \"=https\"\n"
            } else {
                "proto-redir = \"=http,https\"\n"
            });
        }
        append_option(&mut config, "url", &self.url);
        for header in &self.headers {
            append_option(&mut config, "header", header);
        }
        if !self.body.is_empty() {
            append_option(&mut config, "data-raw", &self.body);
        }
        config
    }

    pub(super) fn send(&self, cancel: Option<oneshot::Receiver<()>>) -> Result<String> {
        let mut command = system_command("curl.exe")?;
        command.args(["-q", "--config", "-"]);
        capture(command, Some(&self.config()), cancel)
    }
}

fn append_option(config: &mut String, key: &str, value: &str) {
    config.push_str(key);
    config.push_str(" = \"");
    for ch in value.chars() {
        match ch {
            '\\' => config.push_str("\\\\"),
            '"' => config.push_str("\\\""),
            '\r' => config.push_str("\\r"),
            '\n' => config.push_str("\\n"),
            '\t' => config.push_str("\\t"),
            _ => config.push(ch),
        }
    }
    config.push_str("\"\n");
}

pub(in crate::settings) fn system_command(name: &str) -> Result<Command> {
    let root = std::env::var_os("SystemRoot").context("Windows system directory is unavailable")?;
    let mut command = Command::new(PathBuf::from(root).join("System32").join(name));
    command.creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

pub(in crate::settings) fn capture(
    command: Command,
    input: Option<&str>,
    cancel: Option<oneshot::Receiver<()>>,
) -> Result<String> {
    // Leave room for all traceroute probes and DNS lookup.
    capture_with_timeout(command, input, cancel, Duration::from_secs(60))
}

pub(super) fn capture_with_timeout(
    mut command: Command,
    input: Option<&str>,
    cancel: Option<oneshot::Receiver<()>>,
    limit: Duration,
) -> Result<String> {
    let mut errors = tempfile::tempfile()?;
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(errors.try_clone()?);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (status, output) = runtime.block_on(async {
        let mut child = tokio::process::Command::from(command)
            .kill_on_drop(true)
            .spawn()
            .context("Could not launch the Windows utility")?;
        let mut stdin = child.stdin.take();
        let stdout = child.stdout.take().context("Missing utility output")?;
        let write = async move {
            if let Some(input) = input {
                stdin.as_mut().context("Missing utility input")?.write_all(input.as_bytes()).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        let read = async move {
            let mut output = Vec::new();
            stdout.take(OUTPUT_LIMIT + 1).read_to_end(&mut output).await?;
            ensure!(output.len() as u64 <= OUTPUT_LIMIT, "Utility output exceeded 128 KiB");
            Ok::<_, anyhow::Error>(output)
        };
        let cancelled = async {
            match cancel {
                Some(signal) => { let _ = signal.await; }
                None => std::future::pending().await,
            }
        };
        let result = tokio::select! {
            _ = cancelled => Err(anyhow::anyhow!("Cancelled")),
            _ = tokio::time::sleep(limit) => Err(anyhow::anyhow!("Utility timed out after {} seconds", limit.as_secs())),
            result = async { tokio::try_join!(write, read, async { Ok::<_, anyhow::Error>(child.wait().await?) }) } => result,
        };
        if result.is_err() {
            let _ = child.kill().await;
        }
        result.map(|(_, output, status)| (status, output))
    })?;
    std::io::Seek::rewind(&mut errors)?;
    let mut stderr = Vec::new();
    errors.take(4096).read_to_end(&mut stderr)?;
    let stdout = String::from_utf8_lossy(&output);
    let stderr = String::from_utf8_lossy(&stderr);
    Ok(if status.success() {
        stdout.into_owned()
    } else {
        format!("{stdout}\n{stderr}\nUtility exited with {status}")
    })
}
