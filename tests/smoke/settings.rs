use super::*;
use crate::{settings_sidebar_smoke as sidebar, workspace_smoke};
use anyhow::Context as _;

pub(crate) async fn verify_settings_layout(
    workspace: &Entity<Workspace>,
    tab: &Entity<SettingsTab>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let (original, preferred) = cx.update(|window, cx| {
        anyhow::ensure!(
            Category::ALL.first() == Some(&Category::General)
                && tab.read(cx).category == Category::General,
            "Settings should open on General at the top of the sidebar"
        );
        Ok::<_, anyhow::Error>((
            window.viewport_size(),
            workspace.read(cx).settings_sidebar_width,
        ))
    })??;
    let result = check_responsive_rows(workspace, tab, original.height, preferred, cx).await;
    workspace_smoke::resize_and_paint(cx, original).await?;
    cx.update(|_, cx| {
        workspace.update(cx, |view, cx| {
            view.settings_sidebar_width = preferred;
            cx.notify();
        });
    })?;
    result
}

async fn check_responsive_rows(
    workspace: &Entity<Workspace>,
    tab: &Entity<SettingsTab>,
    height: Pixels,
    preferred: Pixels,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    // Keep content below the 680px maximum so a divider drag must resize the rows.
    let wide = size(px(900.), height);
    workspace_smoke::resize_and_paint(cx, wide).await?;
    check_compact_spacing(workspace, tab, cx).await?;
    let initial = check_pages(workspace, tab, Some(preferred), cx).await?;
    let layout = cx.update(|_, cx| sidebar::layout(cx))??;
    let divider = layout
        .divider
        .context("Missing Settings divider before drag")?;
    sidebar::drag(cx, divider.center())?;
    workspace_smoke::painted(cx).await?;
    let widened = cx
        .update(|_, cx| sidebar::layout(cx))??
        .navigation
        .size
        .width;
    let delta = widened - layout.navigation.size.width;
    anyhow::ensure!(delta > px(16.), "Settings divider did not move: {delta:?}");
    let resized = check_pages(workspace, tab, Some(widened), cx).await?;
    for (&name, before) in &initial {
        let after = resized[name];
        anyhow::ensure!(
            (after.left() - before.left() - delta).abs() <= px(2.)
                && (after.right() - before.right()).abs() <= px(2.),
            "{name} did not follow the Settings divider by {delta:?}: {before:?} → {after:?}"
        );
    }
    println!("GPUI Settings panel layout aligned after sidebar drag");

    workspace_smoke::resize_and_paint(cx, size(px(620.), height)).await?;
    check_pages(workspace, tab, None, cx).await?;
    println!("GPUI Settings panel layout aligned with narrow category dropdown");

    workspace_smoke::resize_and_paint(cx, wide).await?;
    let restored = check_pages(workspace, tab, Some(widened), cx).await?;
    for (name, before) in resized {
        let after = restored[name];
        anyhow::ensure!(
            (after.left() - before.left()).abs() <= px(2.)
                && (after.right() - before.right()).abs() <= px(2.),
            "{name} changed alignment after returning to wide Settings: {before:?} → {after:?}"
        );
        println!("GPUI Settings / {name} panel layout passed");
    }
    println!("GPUI Settings panel layout restored after widening the window");
    Ok(())
}

async fn check_compact_spacing(
    workspace: &Entity<Workspace>,
    tab: &Entity<SettingsTab>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let original = cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.select_settings_entry(tab, Category::General, None, window, cx);
        });
        crate::ui::density(cx)
    })?;
    let measured = async {
        let mut heights = Vec::new();
        for density in [crate::ui::Density::Standard, crate::ui::Density::Compact] {
            cx.update(|window, cx| {
                panel_layout::begin(cx);
                cx.set_global(density);
                workspace.update(cx, |_, cx| cx.notify());
                window.refresh();
            })?;
            workspace_smoke::painted(cx).await?;
            heights.push(cx.update(|_, cx| panel_layout::option_height(cx, "Compact mode"))??);
        }
        anyhow::ensure!(
            heights[1] < heights[0],
            "Compact mode did not reduce the rendered row height: {heights:?}"
        );
        Ok::<_, anyhow::Error>(())
    }
    .await;
    cx.update(|window, cx| {
        cx.set_global(original);
        workspace.update(cx, |_, cx| cx.notify());
        window.refresh();
    })?;
    measured?;
    println!("GPUI Compact mode reduced the rendered Settings row height");
    Ok(())
}

fn check_navigation(layout: sidebar::Layout, sidebar_width: Option<Pixels>) -> anyhow::Result<()> {
    let nav = layout.navigation;
    let content = layout.content;
    let close = |a: Pixels, b: Pixels| (a - b).abs() <= px(1.);
    let aligned = match (sidebar_width, layout.divider) {
        (Some(width), Some(divider)) => {
            close(nav.size.width, width)
                && divider.size.width > px(0.)
                && close(nav.right() - crate::ui::space::SM, divider.center().x)
                && close(nav.right() + divider.size.width, content.left())
                && close(nav.top() + crate::ui::space::SM, divider.top())
                && close(nav.bottom() - crate::ui::space::SM, divider.bottom())
                && close(nav.top(), content.top())
        }
        (None, None) => {
            nav.size.height > px(0.)
                && close(nav.bottom(), content.top())
                && close(nav.left(), content.left())
                && close(nav.right(), content.right())
        }
        _ => false,
    };
    anyhow::ensure!(
        aligned && content.size.width > px(0.) && content.size.height > px(0.),
        "Unexpected navigation for sidebar width {sidebar_width:?}: {layout:?}"
    );
    Ok(())
}

async fn check_pages(
    workspace: &Entity<Workspace>,
    tab: &Entity<SettingsTab>,
    sidebar_width: Option<Pixels>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<HashMap<&'static str, Bounds<Pixels>>> {
    let mut panels = HashMap::new();
    for category in Category::ALL
        .into_iter()
        .chain(Category::UTILITIES.into_iter().skip(1).map(Category::Tool))
    {
        cx.update(|window, cx| {
            panel_layout::begin(cx);
            sidebar::begin(cx);
            workspace.update(cx, |view, cx| {
                view.select_settings_entry(tab, category, None, window, cx);
            });
            // Populate previews in the disposable Settings tab without executing any actions.
            match category {
                Category::CommandLibrary => {
                    let entry = super::super::command_catalog::entries(&[])
                        .next()
                        .context("Command library needs a built-in fixture")?;
                    let library = tab.read(cx).command_library.clone();
                    library.update(cx, |view, cx| view.choose(entry.into_owned(), window, cx));
                }
                Category::Tool(tool) => {
                    let toolbox = tab.read(cx).toolbox.clone();
                    toolbox.update(cx, |view, cx| {
                        view.result(tool, Ok("Fixture output\nSecond line".into()), cx);
                    });
                }
                _ => {}
            }
            Ok::<_, anyhow::Error>(())
        })??;
        workspace_smoke::painted(cx).await?;
        let panel = cx.update(|_, cx| {
            let state = tab.read(cx);
            anyhow::ensure!(
                state.category == category
                    && state.jump.is_none()
                    && state.search.read(cx).value().is_empty(),
                "Settings did not open the unhighlighted {} page",
                category.label()
            );
            let layout = sidebar::layout(cx)?;
            check_navigation(layout, sidebar_width)?;
            if sidebar_width.is_some() {
                panel_layout::require_panel(cx, "Settings sidebar")?;
            }
            check_page(category, cx).with_context(|| format!("Settings → {}", category.label()))?;
            panel_layout::check_settings_alignment(cx, category.label(), layout.content)
        })??;
        panels.insert(category.label(), panel);
    }
    Ok(panels)
}

fn check_page(category: Category, cx: &App) -> anyhow::Result<()> {
    use crate::panel_layout::require;

    require(cx, Part::SettingsPage(category.label()))?;
    panel_layout::require_panel(cx, "Settings background")?;
    panel_layout::check_cards(
        cx,
        !matches!(
            category,
            Category::Ssh | Category::CommandLibrary | Category::About
        ),
    )?;
    match category {
        Category::General | Category::Kubernetes => {
            require(cx, Part::SettingsStack(category.label()))?;
        }
        Category::Ssh => {
            require(cx, Part::SettingsStack("Saved connections list"))?;
            require(cx, Part::ConnectionFolder)?;
        }
        Category::CommandLibrary => {
            require(cx, Part::CommandList)?;
            require(cx, Part::CommandEntry)?;
            require(cx, Part::CommandPreview)?;
        }
        Category::Tool(tool) => {
            require(cx, Part::SettingsStack(tool.label()))?;
            require(cx, Part::SettingsStack("Tool results"))?;
            require(cx, Part::ToolResult)?;
        }
        Category::About => {}
        _ => unreachable!("Workspace tools have separate smoke checks"),
    }
    if matches!(
        category,
        Category::General | Category::Ssh | Category::About
    ) {
        for &(page, label, _) in OPTIONS {
            if page == category {
                require(cx, Part::SettingsOption(label))?;
            }
        }
    }
    Ok(())
}

pub(crate) async fn verify_search(
    tab: &Entity<SettingsTab>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    for action in SwitcherAction::ALL {
        let query = action.title().to_lowercase();
        anyhow::ensure!(
            matching_options(&query).any(|item| item == (Category::General, action.title())),
            "Missing switcher setting: {query}"
        );
    }
    for entry in [
        Category::Launch(WorkspaceTool::Broadcast),
        Category::Launch(WorkspaceTool::Tunnels),
        Category::Launch(WorkspaceTool::Kubernetes),
        Category::Launch(WorkspaceTool::KubernetesForwards),
    ] {
        let query = format!("{} {}", entry.section_label(), entry.label()).to_lowercase();
        anyhow::ensure!(
            matching_options(&query).next() == Some((entry, entry.label())),
            "Settings search should open {query} directly"
        );
    }
    for (query, category, label) in [
        ("ssh & cloud", Category::Ssh, "Saved connections"),
        ("save workspace", Category::General, "Save workspace"),
        ("jump host", Category::Ssh, "Saved connections"),
        ("version", Category::About, "Version"),
        ("appearance midnight ink", Category::General, "Theme"),
        ("terminal font size", Category::General, "Font size"),
        (
            "session logs record",
            Category::General,
            "Record new sessions",
        ),
        (
            "windows integration",
            Category::General,
            "Open with Relay in File Explorer",
        ),
        ("features switcher", Category::General, "Quick tab switcher"),
        (
            "utilities cron",
            Category::Tool(Tool::Cron),
            Tool::Cron.label(),
        ),
        (
            "utilities api",
            Category::Tool(Tool::Api),
            Tool::Api.label(),
        ),
        ("wave speed", Category::General, "Active tab animation"),
    ] {
        cx.update(|window, cx| {
            let search = tab.read(cx).search.clone();
            search.update(cx, |state, cx| {
                state.set_value(query, window, cx);
                state.focus_handle(cx).focus(window, cx);
            });
        })?;
        crate::connections_smoke::press(cx, &["enter"]).await?;
        crate::workspace_smoke::painted(cx).await?;
        anyhow::ensure!(
            cx.update(|_, cx| {
                let state = tab.read(cx);
                state.category == category
                    && state.jump == Some(label)
                    && state.search.read(cx).value().is_empty()
            })?,
            "Settings search did not jump to {label}"
        );
    }
    println!("GPUI Settings search jumps to options across categories");
    Ok(())
}
