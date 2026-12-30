//! Kubernetes command execution, dashboard, resources, and log streams.

mod client;
pub(crate) mod dashboard;
pub(crate) mod logs;
mod plan;
mod presets;
pub(crate) mod refresh;
pub(crate) mod resources;
mod results;

pub(crate) use client::{
    CUSTOM_PRESETS_PREFERENCE, DEFAULT_EXECUTABLE, EXECUTABLE_PREFERENCE, KUBECONFIG_PREFERENCE,
    PROFILE_PREFIX, capture, command, contexts, join_kubeconfigs, profile, run_check,
    saved_profile,
};
pub(crate) use plan::{CustomPreset, RunPlan, command_suggestion, custom_plan};
pub(crate) use presets::Preset;
pub(crate) use results::{CheckResult, PodRow, Status};

/// Copy contiguous runs instead of re-encoding each character. Preserve the
/// existing output sanitization policy for command output and live logs.
fn append_clean_text(output: &mut String, text: &str, preserve_cr: bool) {
    let mut start = 0;
    for (index, character) in text.char_indices() {
        let strip = match character {
            '\n' | '\t' => false,
            '\r' => !preserve_cr,
            _ => character.is_control(),
        };
        if strip {
            output.push_str(&text[start..index]);
            start = index + character.len_utf8();
        }
    }
    output.push_str(&text[start..]);
}

#[cfg(test)]
use client::command_output;
#[cfg(test)]
use results::pod_rows;
#[cfg(test)]
#[path = "../../../tests/unit/kubernetes.rs"]
mod tests;
