//! Pod discovery and the scoped command for a selected container.

use crate::{kubernetes, ui::clean_output_chars};
use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pod {
    pub(super) context: String,
    pub(super) namespace: String,
    pub(super) name: String,
    pub(super) container: String,
}

impl Pod {
    pub(super) fn label(&self) -> String {
        let mut label = String::new();
        self.write_label(&mut label);
        label
    }

    pub(super) fn write_label(&self, label: &mut String) {
        use std::fmt::Write as _;
        label.clear();
        write!(
            label,
            "{} / {}/{} / {}",
            self.context, self.namespace, self.name, self.container
        )
        .expect("writing to String cannot fail");
    }

    pub(super) fn command(&self, exe: &str, kubeconfig: Option<&str>) -> Command {
        let mut command = kubernetes::command(exe, kubeconfig);
        command.args([
            &format!("--context={}", self.context),
            &format!("--namespace={}", self.namespace),
            "logs",
            "--follow",
            "--tail=100",
            "--timestamps",
            &format!("--container={}", self.container),
            &format!("pod/{}", self.name),
        ]);
        command
    }
}

pub(super) fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

pub(super) fn parse_pods(context: &str, bytes: &[u8]) -> Vec<Pod> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let namespace = fields.next().filter(|name| valid_name(name))?;
            let name = fields.next().filter(|name| valid_name(name))?;
            Some((namespace, name, fields.next()?))
        })
        .flat_map(|(namespace, name, containers)| {
            containers
                .split_ascii_whitespace()
                .filter(|name| valid_name(name))
                .map(move |container| Pod {
                    context: context.into(),
                    namespace: namespace.into(),
                    name: name.into(),
                    container: container.into(),
                })
        })
        .take(2000)
        .collect()
}

pub(super) fn discover(
    exe: &str,
    kubeconfig: Option<&str>,
    context: &str,
    namespace: &str,
    cancel: &AtomicBool,
) -> anyhow::Result<Vec<Pod>> {
    let mut command = kubernetes::command(exe, kubeconfig);
    command.args([
        &format!("--context={context}"),
        "--request-timeout=10s",
        "get",
        "pods",
    ]);
    if namespace.is_empty() {
        command.arg("--all-namespaces");
    } else {
        command.arg(format!("--namespace={namespace}"));
    }
    command.args(["-o",r#"jsonpath={range .items[*]}{.metadata.namespace}{"\t"}{.metadata.name}{"\t"}{range .spec.containers[*]}{.name}{" "}{end}{"\n"}{end}"#]);
    let (success, stdout, stderr) =
        kubernetes::capture(&mut command, Duration::from_secs(12), || {
            cancel.load(Ordering::Relaxed)
        })?;
    anyhow::ensure!(
        success,
        "{}",
        clean_output_chars(&String::from_utf8_lossy(&stderr))
            .take(300)
            .collect::<String>()
    );
    Ok(parse_pods(context, &stdout))
}
