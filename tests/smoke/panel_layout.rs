use crate::*;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Part {
    BroadcastColumns,
    BroadcastOutput(usize),
    BroadcastHeader(usize),
    TunnelForm,
    TunnelFields,
    ContextPicker,
    NamespacePicker,
    DestinationPicker,
    KubernetesForwardRow,
    ForwardList,
    ForwardHeading,
    ForwardRow(usize),
    ForwardActions(usize),
    SettingsPage(&'static str),
    SettingsStack(&'static str),
    SettingsOption(&'static str),
    ConnectionFolder,
    CommandList,
    CommandEntry,
    CommandPreview,
    ToolResult,
    Toolbar,
    ResourcePanel,
    LiveLogsPanel,
    ContextCard(usize),
    ContextHeader(usize),
    PodRow,
    CheckSummary,
    CommandOutput,
}

#[derive(Default)]
struct PanelLayout {
    panels: RefCell<HashMap<&'static str, bool>>,
    result_tabs: RefCell<HashMap<usize, bool>>,
    options: std::cell::Cell<(usize, bool)>,
    checks: RefCell<HashMap<Part, bool>>,
    status_left: RefCell<HashMap<Part, Pixels>>,
    child_bounds: RefCell<HashMap<Part, Vec<Bounds<Pixels>>>>,
}
impl Global for PanelLayout {}

pub(crate) fn begin(cx: &mut App) {
    cx.set_global(PanelLayout::default());
}

// Compare against theme tokens independently of the production card builders.
pub(crate) fn matches_surface(element: &mut Div, color: Hsla, framed: bool, cx: &App) -> bool {
    let mut expected = div()
        .rounded(crate::ui::tokens::PANEL_RADIUS)
        .bg(color)
        .when(framed, |panel| {
            panel
                .border_1()
                .border_color(cx.theme().border.opacity(0.65))
        });
    let actual = element.style();
    let reference = expected.style();
    actual.background == reference.background
        && actual.corner_radii == reference.corner_radii
        && actual.border_widths == reference.border_widths
        && actual.border_color == reference.border_color
}

pub(crate) fn track_sidebar(mut card: Div, name: &'static str, cx: &App) -> Div {
    if let Some(probe) = cx.try_global::<PanelLayout>() {
        let valid = matches_surface(&mut card, cx.theme().ring.opacity(0.10), true, cx);
        probe.panels.borrow_mut().insert(name, valid);
    }
    card
}

pub(crate) fn track_panel(mut panel: Div, name: &'static str, color: Hsla, cx: &App) -> Div {
    if let Some(probe) = cx.try_global::<PanelLayout>() {
        let mut expected = div().bg(color);
        let style = panel.style();
        let valid = style.background == expected.style().background
            && style.border_widths.top.is_none()
            && style.border_widths.bottom.is_none();
        probe.panels.borrow_mut().insert(name, valid);
    }
    panel
}

pub(crate) fn require_panel(cx: &App, name: &'static str) -> anyhow::Result<()> {
    let panels = cx.global::<PanelLayout>().panels.borrow();
    anyhow::ensure!(
        panels.get(name) == Some(&true),
        "Missing {name}, incorrect panel color, corners or border: {panels:?}"
    );
    Ok(())
}

pub(crate) fn track_result_tab(mut tab: Div, index: usize, active: bool, cx: &App) -> Div {
    if let Some(probe) = cx.try_global::<PanelLayout>() {
        let mut expected = div()
            .rounded(crate::ui::tokens::CONTROL_RADIUS)
            .when(active, |el| el.bg(cx.theme().ring.opacity(0.18)));
        let style = tab.style();
        let valid = style.border_widths.top.is_none()
            && style.border_widths.bottom.is_none()
            && style.corner_radii == expected.style().corner_radii
            && style.background == expected.style().background;
        probe.result_tabs.borrow_mut().insert(index, valid);
    }
    tab
}

pub(crate) fn track_option(mut row: Div, cx: &App) -> Div {
    if let Some(probe) = cx.try_global::<PanelLayout>() {
        let valid = matches_surface(&mut row, cx.theme().secondary.opacity(0.45), true, cx);
        let (seen, failed) = probe.options.get();
        probe.options.set((seen + 1, failed || !valid));
    }
    row
}

pub(crate) fn check_cards(cx: &App, require_options: bool) -> anyhow::Result<()> {
    let probe = cx.global::<PanelLayout>();
    let (seen, failed) = probe.options.get();
    anyhow::ensure!(
        (!require_options || seen > 0) && !failed,
        "Missing or incorrectly styled option cards ({seen} recorded, failed={failed})"
    );
    Ok(())
}

pub(crate) fn track(mut element: Div, part: Part, cx: &App) -> Div {
    if !cx.has_global::<PanelLayout>() {
        return element;
    }
    let fill = cx.theme().secondary.opacity(0.45);
    let surface = match part {
        Part::SettingsStack("Saved connections list") => {
            matches_surface(&mut element, cx.theme().ring.opacity(0.10), true, cx)
        }
        Part::Toolbar | Part::ContextCard(_) | Part::CheckSummary | Part::ForwardRow(_) => {
            matches_surface(&mut element, fill, false, cx)
        }
        Part::KubernetesForwardRow
        | Part::ForwardList
        | Part::CommandPreview
        | Part::CommandEntry
        | Part::ToolResult
        | Part::BroadcastOutput(_) => matches_surface(&mut element, fill, true, cx),
        _ => {
            let style = element.style();
            style.background.is_none()
                && style.border_widths == div().style().border_widths
                && style.corner_radii == div().style().corner_radii
        }
    };
    element.on_children_prepainted(move |bounds, _, cx| {
        let visible = |rect: &Bounds<Pixels>| rect.size.width > px(0.) && rect.size.height > px(0.);
        let layout = match part {
            Part::BroadcastColumns => matches!(bounds.as_slice(), [first, second, ..]
                if visible(first) && visible(second) && first.right() < second.left()),
            Part::SettingsPage(_) => matches!(bounds.as_slice(), [title, panel]
                if visible(title) && visible(panel)
                    && (panel.top() - title.bottom() - crate::ui::space::SM).abs() <= px(1.)
                    && (title.left() - panel.left()).abs() <= px(1.)),
            Part::SettingsStack(_) => {
                bounds.len() >= 2
                    && bounds.iter().all(visible)
                    && bounds
                        .windows(2)
                        .all(|pair| pair[0].bottom() < pair[1].top())
            }
            Part::CommandList => matches!(bounds.as_slice(), [first, second, ..]
                if visible(first) && visible(second) && first.bottom() <= second.top() + px(1.)),
            Part::CommandPreview => matches!(bounds.as_slice(), [header, code] if visible(header) && visible(code) && header.bottom() <= code.top()),
            Part::SettingsOption(_) | Part::ToolResult => {
                matches!(bounds.as_slice(), [content] if visible(content))
            }
            Part::ConnectionFolder | Part::CommandEntry => {
                matches!(bounds.as_slice(), [label, detail, ..]
                    if visible(label) && visible(detail) && label.right() <= detail.left()
                        && (label.center().y - detail.center().y).abs() <= px(1.))
            }
            Part::BroadcastHeader(_) | Part::ForwardHeading | Part::ForwardRow(_) => {
                matches!(bounds.as_slice(), [label, status]
                if visible(label) && visible(status) && label.right() < status.left()
                    && (label.center().y - status.center().y).abs() <= px(1.))
            }
            Part::TunnelForm => matches!(bounds.as_slice(), [session, endpoints]
                if visible(session) && visible(endpoints) && session.bottom() < endpoints.top()),
            Part::ForwardList => {
                matches!(bounds.as_slice(), [first, second, third, ..]
                if visible(first) && visible(second) && visible(third)
                    && first.bottom() < second.top() && second.bottom() < third.top())
            }
            Part::ContextPicker | Part::NamespacePicker | Part::DestinationPicker => {
                matches!(bounds.as_slice(), [left, right]
                    if visible(left) && visible(right) && left.right() <= right.left() + px(1.))
            }
            Part::TunnelFields | Part::KubernetesForwardRow => {
                // The picker and port fields may wrap onto a second line.
                bounds.len() >= 3
                    && bounds.iter().all(visible)
                    && bounds.windows(2).all(|pair| {
                        pair[0].right() <= pair[1].left() + px(1.)
                            || pair[0].bottom() <= pair[1].top() + px(1.)
                    })
            }
            Part::ForwardActions(0) => matches!(bounds.as_slice(), [status, stop]
                if visible(status) && visible(stop) && status.right() < stop.left()
                    && (status.center().y - stop.center().y).abs() <= px(1.)),
            Part::ForwardActions(_) => matches!(bounds.as_slice(), [status] if visible(status)),
            Part::BroadcastOutput(_)
            | Part::ContextCard(_)
            | Part::CheckSummary
            | Part::CommandOutput => matches!(bounds.as_slice(), [header, body, ..]
                    if visible(header) && visible(body) && header.bottom() <= body.top() + px(1.)),
            Part::PodRow => {
                bounds.len() == 6
                    && bounds.iter().all(visible)
                    && bounds
                        .windows(2)
                        .all(|pair| pair[0].right() <= pair[1].left() + px(1.))
            }
            Part::ResourcePanel | Part::LiveLogsPanel => bounds.first().is_some_and(visible),
            Part::ContextHeader(_) | Part::Toolbar => {
                bounds.len() >= 3 && bounds.iter().take(3).all(visible)
            }
        };
        let probe = cx.global::<PanelLayout>();
        if let (Part::ForwardHeading | Part::ForwardRow(_), Some(status)) = (part, bounds.get(1)) {
            probe.status_left.borrow_mut().insert(part, status.left());
        }
        if matches!(
            part,
            Part::Toolbar
                | Part::SettingsPage(_)
                | Part::SettingsStack(_)
                | Part::SettingsOption(_)
                | Part::BroadcastColumns
                | Part::TunnelFields
                | Part::KubernetesForwardRow
                | Part::ContextPicker
                | Part::NamespacePicker
                | Part::DestinationPicker
        ) {
            probe.child_bounds.borrow_mut().insert(part, bounds);
        }
        probe.checks.borrow_mut().insert(part, surface && layout);
    })
}

pub(crate) fn forward_controls(cx: &App) -> anyhow::Result<[Bounds<Pixels>; 10]> {
    let geometry = cx.global::<PanelLayout>().child_bounds.borrow();
    let fields = |part| {
        require(cx, part)?;
        geometry
            .get(&part)
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow::anyhow!("Missing {part:?}"))
    };
    let [_, _, service, resource, local, _, start] = fields(Part::KubernetesForwardRow)? else {
        anyhow::bail!("Missing Kubernetes forwarding controls");
    };
    let pair = |part| {
        let [first, second] = fields(part)? else {
            anyhow::bail!("Missing picker or adjacent input for {part:?}");
        };
        Ok::<_, anyhow::Error>((*first, *second))
    };
    let (context, context_input) = pair(Part::ContextPicker)?;
    let (namespace, namespace_input) = pair(Part::NamespacePicker)?;
    let (remote, ports) = pair(Part::DestinationPicker)?;
    Ok([
        context,
        context_input,
        namespace,
        namespace_input,
        *service,
        *resource,
        *local,
        remote,
        ports,
        *start,
    ])
}

pub(crate) fn kubernetes_view_controls(cx: &App) -> anyhow::Result<[Point<Pixels>; 2]> {
    require(cx, Part::Toolbar)?;
    let geometry = cx.global::<PanelLayout>().child_bounds.borrow();
    let Some([_, resources, logs, ..]) = geometry.get(&Part::Toolbar).map(Vec::as_slice) else {
        anyhow::bail!("Missing Resources or Live logs button in Kubernetes toolbar");
    };
    Ok([resources.center(), logs.center()])
}

pub(crate) fn kubernetes_panels(cx: &App) -> [bool; 2] {
    let checks = cx.global::<PanelLayout>().checks.borrow();
    [Part::ResourcePanel, Part::LiveLogsPanel].map(|part| checks.get(&part) == Some(&true))
}

pub(crate) fn option_height(cx: &App, label: &'static str) -> anyhow::Result<Pixels> {
    cx.global::<PanelLayout>()
        .child_bounds
        .borrow()
        .get(&Part::SettingsOption(label))
        .and_then(|children| children.first())
        .map(|bounds| bounds.size.height)
        .ok_or_else(|| anyhow::anyhow!("Missing Settings option {label}"))
}

pub(crate) fn check_settings_alignment(
    cx: &App,
    page: &'static str,
    content: Bounds<Pixels>,
) -> anyhow::Result<Bounds<Pixels>> {
    let geometry = cx.global::<PanelLayout>().child_bounds.borrow();
    let panel = geometry
        .get(&Part::SettingsPage(page))
        .and_then(|children| children.get(1))
        .copied()
        .ok_or_else(|| anyhow::anyhow!("Missing Settings panel for {page}"))?;
    let left = panel.left() - content.left();
    let right = content.right() - panel.right();
    anyhow::ensure!(
        left > px(0.) && right > px(0.) && (left - right).abs() <= px(2.),
        "{page} has uneven content margins: left {left:?}, right {right:?}"
    );
    anyhow::ensure!(
        (left - crate::ui::density(cx).page()).abs() <= px(2.),
        "{page} has unexpected page padding: {left:?} at {:?}",
        content.size.width
    );
    for (part, children) in geometry.iter() {
        if !matches!(part, Part::SettingsStack(_) | Part::SettingsOption(_)) {
            continue;
        }
        // The Connections list is a bordered card inside the settings panel.
        let (left_inset, right_inset) = match (page, part) {
            (_, Part::SettingsStack("Saved connections list")) => {
                let inset = crate::ui::space::SM + px(1.);
                (inset, inset)
            }
            ("About Relay", Part::SettingsOption("Version" | "License" | "Updates")) => (
                crate::settings::tab::ABOUT_ICON_SIZE + crate::ui::space::LG,
                px(0.),
            ),
            _ => (px(0.), px(0.)),
        };
        for (index, row) in children.iter().enumerate() {
            // Settings scrolls vertically; horizontal drift and clipping are regressions.
            anyhow::ensure!(
                (row.left() - panel.left() - left_inset).abs() <= px(1.)
                    && row.right() <= panel.right() - right_inset + px(1.),
                "{page}: {part:?} row {index} is misaligned or too wide: {row:?}, panel {panel:?}"
            );
        }
    }
    Ok(panel)
}

pub(crate) fn require(cx: &App, part: Part) -> anyhow::Result<()> {
    let rows = cx.global::<PanelLayout>().checks.borrow();
    anyhow::ensure!(
        rows.get(&part) == Some(&true),
        "Panel style or layout mismatch for {part:?}. Recorded: {rows:?}"
    );
    Ok(())
}

pub(crate) async fn verify_responsive(
    cx: &mut AsyncWindowContext,
    forwarding: Option<bool>,
) -> anyhow::Result<()> {
    let original = cx.update(|window, _| window.viewport_size())?;
    let mut wide = None;
    let wide_width = f32::from(crate::workspace_smoke::WIDE_WIDTH);
    for width in [wide_width, 620., wide_width] {
        cx.update(|window, cx| {
            begin(cx);
            window.refresh();
        })?;
        crate::workspace_smoke::resize_and_paint(cx, size(px(width), original.height)).await?;
        cx.update(|window, cx| {
            let probe = cx.global::<PanelLayout>();
            let geometry = probe.child_bounds.borrow();
            let viewport = window.viewport_size().width;
            let metric = if let Some(kube) = forwarding {
                check_forwards(cx, kube)?;
                let fields = if kube {
                    Part::KubernetesForwardRow
                } else {
                    Part::TunnelFields
                };
                require(cx, fields)?;
                let controls = &geometry[&fields];
                anyhow::ensure!(
                    controls
                        .iter()
                        .all(|field| field.left() >= px(0.) && field.right() <= viewport + px(1.))
                        && (width > 620.
                            || controls
                                .iter()
                                .any(|field| field.top() >= controls[0].bottom())),
                    "{fields:?} clipped or failed to wrap at {width}px"
                );
                probe.status_left.borrow()[&Part::ForwardHeading]
            } else {
                check_broadcast(cx)?;
                let columns = &geometry[&Part::BroadcastColumns];
                anyhow::ensure!(
                    (columns[0].size.width - columns[1].size.width).abs() <= px(1.)
                        && (columns[0].top() - columns[1].top()).abs() <= px(1.)
                        && (columns[0].bottom() - columns[1].bottom()).abs() <= px(1.),
                    "Broadcast output columns are uneven at {width}px"
                );
                columns[0].size.width
            };
            let initial = *wide.get_or_insert(metric);
            anyhow::ensure!(
                if width < wide_width {
                    metric < initial
                } else {
                    (metric - initial).abs() <= px(2.)
                },
                "Panel geometry failed to resize or recover at {width}px: {metric:?} vs {initial:?}"
            );
            Ok::<_, anyhow::Error>(())
        })??;
    }
    crate::workspace_smoke::resize_and_paint(cx, original).await
}

pub(crate) fn check_forwards(cx: &App, kube: bool) -> anyhow::Result<()> {
    check_cards(cx, !kube)?;
    if kube {
        require(cx, Part::KubernetesForwardRow)?;
    } else {
        require(cx, Part::TunnelForm)?;
    }
    require(cx, Part::ForwardList)?;
    require(cx, Part::ForwardHeading)?;
    let positions = cx.global::<PanelLayout>().status_left.borrow();
    let heading = positions[&Part::ForwardHeading];
    for index in 0..2 {
        require(cx, Part::ForwardRow(index))?;
        require(cx, Part::ForwardActions(index))?;
        anyhow::ensure!(
            (positions[&Part::ForwardRow(index)] - heading).abs() <= px(1.),
            "Forward row {index} did not align with the Status heading: {positions:?}"
        );
    }
    println!(
        "GPUI {} panel layout passed",
        crate::forwarding::title(kube)
    );
    Ok(())
}

pub(crate) fn check_broadcast(cx: &App) -> anyhow::Result<()> {
    check_cards(cx, true)?;
    require(cx, Part::BroadcastColumns)?;
    for index in 0..2 {
        require(cx, Part::BroadcastHeader(index))?;
        require(cx, Part::BroadcastOutput(index))?;
    }
    println!("GPUI SSH broadcast panel layout passed");
    Ok(())
}

pub(crate) fn check_result_tabs(cx: &App, count: usize) -> anyhow::Result<()> {
    let tabs = cx.global::<PanelLayout>().result_tabs.borrow();
    for index in 0..count {
        anyhow::ensure!(
            tabs.get(&index) == Some(&true),
            "Missing result tab {index} or unexpected divider, corner radius or color: {tabs:?}"
        );
    }
    Ok(())
}

pub(crate) fn check_dashboard(cx: &App) -> anyhow::Result<()> {
    check_cards(cx, false)?;
    require_panel(cx, "Cluster sidebar")?;

    for part in [
        Part::Toolbar,
        Part::PodRow,
        Part::CheckSummary,
        Part::CommandOutput,
    ] {
        require(cx, part)?;
    }
    for index in 0..4 {
        require(cx, Part::ContextHeader(index))?;
        require(cx, Part::ContextCard(index))?;
    }
    println!("GPUI Kubernetes dashboard panel layout passed");
    Ok(())
}
