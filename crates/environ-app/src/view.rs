//! GPUI rendering for Environ. All views are rebuilt from retained state in `app.rs`.

use std::collections::BTreeSet;

use environ_core::{
    APP_VERSION, Operation, Scope, Severity, ShellId, Variable, catalog, display_path,
    resolve_for_shell,
};
use gpui_kit::component::{
    ActiveTheme, IconName, Theme as KitTheme,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::Input,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{EnvironApp, history_summary};
use crate::state::{
    EditorMode, Filter, FlashKind, Overlay, RestartOutcome, RestartPromptState, file_kind_label,
    looks_secret, summary_text,
};

// ---------------------------------------------------------------------------
// Shared small helpers
// ---------------------------------------------------------------------------

fn section_label(text: &'static str, theme: &KitTheme) -> impl IntoElement {
    div()
        .text_xs()
        .font_bold()
        .text_color(theme.muted_foreground)
        .child(text)
}

fn pill(text: impl Into<SharedString>, bg: Hsla, fg: Hsla, radius: Pixels) -> impl IntoElement {
    div()
        .px_2()
        .py_1()
        .rounded(radius)
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .line_height(relative(1.0))
        .child(text.into())
}

fn monogram(shell: ShellId, theme: &KitTheme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(28.))
        .rounded(theme.radius)
        .bg(theme.secondary)
        .text_color(theme.secondary_foreground)
        .text_xs()
        .font_bold()
        .child(shell.monogram().to_string())
}

fn form_field(
    label: &'static str,
    control: impl IntoElement,
    theme: &KitTheme,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .w_full()
        .child(
            div()
                .text_xs()
                .font_bold()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(control)
}

fn code_line(text: impl Into<SharedString>, color: Hsla, mono: SharedString) -> impl IntoElement {
    div()
        .w_full()
        .font_family(mono)
        .text_xs()
        .text_color(color)
        .whitespace_nowrap()
        .child(text.into())
}

fn op_pill(op: Operation, theme: &KitTheme) -> impl IntoElement {
    let fg = match op {
        Operation::Unset => theme.danger,
        Operation::Prepend | Operation::Append => theme.info,
        Operation::Set => theme.secondary_foreground,
    };
    pill(op.label(), theme.secondary, fg, theme.radius)
}

fn status_pill(installed: bool, theme: &KitTheme) -> impl IntoElement {
    if installed {
        pill("installed", theme.secondary, theme.success, theme.radius)
    } else {
        pill(
            "not detected",
            theme.secondary,
            theme.muted_foreground,
            theme.radius,
        )
    }
}

// ---------------------------------------------------------------------------
// Render entry point
// ---------------------------------------------------------------------------

impl Render for EnvironApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .relative()
            .size_full()
            .flex()
            .bg(theme.background)
            .text_color(theme.foreground)
            .when(self.fatal.is_some(), |el| el.child(self.render_fatal(cx)))
            .when(self.fatal.is_none(), |el| {
                el.child(self.render_sidebar(cx))
                    .child(self.render_main(cx))
            })
            .when(
                self.fatal.is_none() && self.overlay != Overlay::None,
                |el| el.child(self.render_overlay(cx)),
            )
    }
}

impl EnvironApp {
    fn render_fatal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let error = self.fatal.clone().unwrap_or_default();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .bg(theme.background)
            .child(
                v_flex()
                    .w(px(620.))
                    .gap_3()
                    .p_6()
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .child(div().text_xl().font_bold().child("Environ could not start"))
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            "Your configuration file could not be loaded. Environ has not changed any files. Fix or restore the file shown below, then retry.",
                        ),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.secondary)
                            .font_family(theme.mono_font_family.clone())
                            .text_xs()
                            .child(error),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("Config directory: {}", self.service.paths().config_dir.display())),
                    )
                    .child(
                        h_flex().gap_2().child(
                            Button::new("retry-bootstrap")
                                .primary()
                                .label("Retry")
                                .on_click(cx.listener(|this, _, window, cx| this.retry_bootstrap(window, cx))),
                        ),
                    ),
            )
    }

    // ------------------------------------------------------------------
    // Sidebar
    // ------------------------------------------------------------------

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.active_shell();
        let enabled = self.working.enabled_shells();
        let pending = self.pending_restarts.clone();

        let mut body = v_flex().gap_2();

        body = body.child(
            h_flex()
                .gap_3()
                .items_center()
                .px_4()
                .pt_4()
                .pb_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(34.))
                        .rounded(theme.radius)
                        .bg(theme.primary)
                        .text_color(theme.primary_foreground)
                        .text_lg()
                        .font_bold()
                        .child("E"),
                )
                .child(
                    v_flex()
                        .gap_0()
                        .child(div().text_base().font_bold().child("Environ"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Shell environment manager"),
                        ),
                ),
        );

        body = body.child(div().px_4().pt_2().child(section_label("SHELLS", &theme)));

        if enabled.is_empty() {
            body = body.child(
                div()
                    .px_4()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No shells integrated yet. Pick one to get started."),
            );
        }

        for (idx, shell) in enabled.into_iter().enumerate() {
            let is_active = active == Some(shell) && self.view == crate::state::MainView::Workspace;
            let count = resolve_for_shell(&self.working, shell).len();
            let has_pending = pending.iter().any(|p| p.shell == shell);
            let installed = self.is_installed(shell);
            let row =
                h_flex()
                    .id(("sidebar-shell", idx))
                    .mx_2()
                    .px_2()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .rounded(theme.radius)
                    .when(is_active, |el| {
                        el.bg(theme.sidebar_accent)
                            .text_color(theme.sidebar_accent_foreground)
                    })
                    .hover(|s| s.bg(theme.sidebar_accent))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_active_shell(shell, cx)))
                    .child(monogram(shell, &theme))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_bold().child(shell.display_name()))
                                    .when(!installed, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child("not installed"),
                                        )
                                    })
                                    .when(has_pending, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .font_bold()
                                                .text_color(theme.warning)
                                                .child("⟳ restart"),
                                        )
                                    }),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                format!("{count} variable{}", if count == 1 { "" } else { "s" }),
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{count}")),
                    );
            body = body.child(row);
        }

        body = body.child(
            div().px_2().pt_1().child(
                Button::new("open-add-shell")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .label("Add shell")
                    .on_click(cx.listener(|this, _, _, cx| this.open_add_shell(cx))),
            ),
        );

        body = body.child(div().mx_4().my_2().h(px(1.)).bg(theme.sidebar_border));
        body = body.child(div().px_4().child(section_label("WORKSPACE", &theme)));

        let nav_items: [(crate::state::MainView, &'static str); 4] = [
            (crate::state::MainView::Workspace, "Environment"),
            (crate::state::MainView::History, "History & backups"),
            (crate::state::MainView::Settings, "Settings"),
            (crate::state::MainView::About, "About"),
        ];
        for (idx, (view, label)) in nav_items.into_iter().enumerate() {
            let selected = self.view == view;
            let row = h_flex()
                .id(("sidebar-nav", idx))
                .mx_2()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .rounded(theme.radius)
                .text_sm()
                .when(selected, |el| {
                    el.bg(theme.sidebar_accent)
                        .text_color(theme.sidebar_accent_foreground)
                })
                .hover(|s| s.bg(theme.sidebar_accent))
                .on_click(cx.listener(move |this, _, _, cx| match view {
                    crate::state::MainView::Workspace => this.show_workspace(cx),
                    crate::state::MainView::History => this.show_history(cx),
                    crate::state::MainView::Settings => this.show_settings(cx),
                    crate::state::MainView::About => this.show_about(cx),
                }))
                .child(div().size(px(6.)).rounded_full().bg(if selected {
                    theme.primary
                } else {
                    theme.muted
                }))
                .child(div().child(label));
            body = body.child(row);
        }

        v_flex()
            .w(px(252.))
            .h_full()
            .flex_shrink_0()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("Environ {APP_VERSION} · local-only")),
            )
    }

    // ------------------------------------------------------------------
    // Main column: header, flash, view dispatch
    // ------------------------------------------------------------------

    fn render_main(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.render_header(cx))
            .when(self.flash.is_some(), |el| el.child(self.render_flash(cx)))
            .child(match self.view {
                crate::state::MainView::Workspace => self.render_workspace(cx).into_any_element(),
                crate::state::MainView::History => self.render_history(cx).into_any_element(),
                crate::state::MainView::Settings => self.render_settings(cx).into_any_element(),
                crate::state::MainView::About => self.render_about(cx).into_any_element(),
            })
    }

    fn render_flash(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(flash) = self.flash.clone() else {
            return div().into_any_element();
        };
        let color = match flash.kind {
            FlashKind::Info => theme.info,
            FlashKind::Success => theme.success,
            FlashKind::Warning => theme.warning,
            FlashKind::Error => theme.danger,
        };
        h_flex()
            .mx_4()
            .mt_3()
            .px_3()
            .py_2()
            .gap_2()
            .items_start()
            .rounded(theme.radius)
            .border_1()
            .border_color(color)
            .bg(theme.secondary)
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .text_color(theme.foreground)
                    .child(flash.text),
            )
            .child(
                Button::new("dismiss-flash")
                    .ghost()
                    .xsmall()
                    .label("Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.flash = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut left = v_flex().gap_1().min_w_0().flex_1();
        let mut right = h_flex().gap_2().items_center().flex_shrink_0();

        if self.view == crate::state::MainView::Workspace {
            if let Some(shell) = self.active_shell() {
                let targets = self.targets_for(shell);
                let mut target_chips = h_flex().gap_2().items_center();
                for (idx, target) in targets.iter().enumerate() {
                    let label = display_path(target);
                    target_chips = target_chips.child(
                        Button::new(("header-target", idx))
                            .outline()
                            .xsmall()
                            .label(label)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open_targets(shell, cx)),
                            ),
                    );
                }
                target_chips = target_chips.child(
                    Button::new("header-edit-targets")
                        .ghost()
                        .xsmall()
                        .label("Edit targets")
                        .on_click(cx.listener(move |this, _, _, cx| this.open_targets(shell, cx))),
                );
                left = left.child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(div().text_xl().font_bold().child(shell.display_name()))
                        .when(!self.is_installed(shell), |el| {
                            el.child(status_pill(false, &theme))
                        })
                        .child(target_chips),
                );
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("New terminals use the updated environment after you apply. Shells that are already open keep their current environment."),
                );
            } else {
                left = left.child(div().text_xl().font_bold().child("Set up your shells"));
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Choose a shell below. Nothing is written until you review and apply the changes."),
                );
            }

            if !self.pending_restarts.is_empty() {
                let count = self.pending_restarts.len();
                right = right.child(
                    Button::new("header-restart-pending")
                        .warning()
                        .label(format!("⟳ Restart pending · {count}"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_restart_from_pending(cx))),
                );
            }

            let pending_count = self.pending_count();
            let label = if pending_count > 0 {
                format!("Review & apply · {pending_count}")
            } else if !self.drift.is_empty() {
                "Review & apply · re-apply".to_string()
            } else {
                "Review & apply".to_string()
            };
            right = right.child(
                Button::new("header-review-apply")
                    .primary()
                    .label(label)
                    .disabled(!self.has_applyable_work())
                    .on_click(cx.listener(|this, _, _, cx| this.open_preview(cx))),
            );
        } else {
            left = left.child(div().text_xl().font_bold().child(self.view.label()));
            left =
                left.child(div().text_xs().text_color(theme.muted_foreground).child(
                    "All changes are local to your user account. No telemetry, no network.",
                ));
        }

        h_flex()
            .flex_shrink_0()
            .px_5()
            .py_4()
            .gap_3()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(theme.border)
            .child(left)
            .child(right)
    }

    // ------------------------------------------------------------------
    // Workspace: onboarding, toolbar, table
    // ------------------------------------------------------------------

    fn render_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.active_shell() else {
            return self.render_onboarding(cx).into_any_element();
        };
        let theme = cx.theme().clone();
        let has_pending = self.pending_restart_for(shell);

        let mut banners = v_flex().gap_2();
        if !self.drift.is_empty() {
            let names = self
                .drift
                .iter()
                .map(|p| display_path(p))
                .collect::<Vec<_>>()
                .join(", ");
            banners = banners.child(
                h_flex()
                    .mx_4()
                    .mt_3()
                    .px_3()
                    .py_2()
                    .gap_3()
                    .items_center()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.warning)
                    .bg(theme.secondary)
                    .child(
                        div().flex_1().text_sm().child(format!(
                            "Managed files changed on disk since the last apply: {names}. Review & apply to repair them."
                        )),
                    )
                    .child(
                        Button::new("banner-reapply")
                            .outline()
                            .small()
                            .label("Review & apply")
                            .on_click(cx.listener(|this, _, _, cx| this.open_preview(cx))),
                    ),
            );
        }
        if has_pending {
            banners = banners.child(
                h_flex()
                    .mx_4()
                    .mt_3()
                    .px_3()
                    .py_2()
                    .gap_3()
                    .items_center()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.primary)
                    .bg(theme.secondary)
                    .child(div().flex_1().text_sm().child(format!(
                        "{} has changes waiting for a restart.",
                        shell.display_name()
                    )))
                    .child(
                        Button::new("banner-restart-now")
                            .primary()
                            .small()
                            .label("Restart now")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.open_restart_from_pending(cx)),
                            ),
                    )
                    .child(
                        Button::new("banner-dismiss")
                            .ghost()
                            .small()
                            .label("Dismiss")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.dismiss_pending(shell, cx)),
                            ),
                    ),
            );
        }

        let filter = self.filter;
        let search = self.search_query.clone();
        let rows: Vec<(Variable, bool)> = self
            .variables_for_active_shell()
            .into_iter()
            .filter(|v| self.var_matches(v, shell, filter, &search))
            .map(|v| (v.clone(), self.shell_has_override_for(&v.name, shell)))
            .collect();
        let total_effective = resolve_for_shell(&self.working, shell).len();
        let has_any_for_shell = !self.variables_for_active_shell().is_empty();
        let pending_count = self.pending_count();

        let mut toolbar_children = h_flex().gap_2().items_center();
        for (idx, f) in Filter::ALL.into_iter().enumerate() {
            toolbar_children = toolbar_children.child(
                Button::new(("filter", idx))
                    .small()
                    .when(filter == f, |b| b.primary())
                    .when(filter != f, |b| b.ghost())
                    .label(f.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx))),
            );
        }

        let list_panel = v_flex()
            .flex_1()
            .min_h_0()
            .mx_4()
            .mb_3()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(
                // Column header
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .bg(theme.secondary)
                    .text_xs()
                    .font_bold()
                    .text_color(theme.muted_foreground)
                    .child(div().w(px(34.)).child("ON"))
                    .child(div().w(px(170.)).child("NAME"))
                    .child(div().flex_1().min_w_0().child("VALUE"))
                    .child(div().w(px(78.)).child("OPERATION"))
                    .child(div().w(px(104.)).child("SCOPE"))
                    .child(div().w(px(136.)).child("")),
            );

        // When the table is empty, show a deliberate empty state instead of a blank panel.
        let empty_panel: Option<AnyElement> = if rows.is_empty() {
            Some(if !has_any_for_shell {
                self.render_table_empty(
                    "No environment variables for this shell yet",
                    "Add a variable or import what is already in its startup files. Changes stay in a draft until you review and apply them.",
                    true,
                    cx,
                )
            } else {
                self.render_table_empty(
                    "No variables match your search or filters",
                    "Try a different search term or clear the filters to see all variables for this shell.",
                    false,
                    cx,
                )
            })
        } else {
            None
        };

        let mut scroll_body = v_flex().w_full();
        if let Some(empty) = empty_panel {
            scroll_body = scroll_body.child(empty);
        } else {
            for (idx, (var, shared_overridden)) in rows.into_iter().enumerate() {
                scroll_body = scroll_body.child(self.render_variable_row(
                    idx,
                    shell,
                    var,
                    shared_overridden,
                    &theme,
                    cx,
                ));
            }
        }

        v_flex()
            .flex_1()
            .min_h_0()
            .child(banners)
            .child(
                // Toolbar
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .w(px(280.))
                            .flex_shrink_0()
                            .child(Input::new(&self.search_input).id("search-input").small().cleanable(true)),
                    )
                    .child(toolbar_children)
                    .child(div().flex_1())
                    .child(
                        Button::new("toolbar-import")
                            .outline()
                            .small()
                            .label("Import…")
                            .on_click(cx.listener(|this, _, _, cx| this.open_import(cx))),
                    )
                    .child(
                        Button::new("toolbar-add")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label("Add variable")
                            .on_click(cx.listener(|this, _, window, cx| this.open_editor_new(window, cx))),
                    ),
            )
            .child(list_panel.child(
                div()
                    .id("var-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(scroll_body),
            ))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{total_effective} effective variable{} for {} · {pending_count} unapplied change{}",
                        if total_effective == 1 { "" } else { "s" },
                        shell.display_name(),
                        if pending_count == 1 { "" } else { "s" }
                    ))
                    .child(format!("Generated: {}", display_path(&self.service.paths().generated_dir))),
            )
            .into_any_element()
    }

    fn var_matches(&self, var: &Variable, shell: ShellId, filter: Filter, search: &str) -> bool {
        let filter_ok = match filter {
            Filter::All => true,
            Filter::ThisShell => !var.scope.is_all(),
            Filter::Shared => var.scope.is_all(),
            Filter::Secrets => var.secret,
            Filter::Disabled => !var.enabled,
        };
        if !filter_ok {
            return false;
        }
        let needle = search.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        var.name.to_lowercase().contains(&needle)
            || var.description.to_lowercase().contains(&needle)
            || var.value.to_lowercase().contains(&needle)
            || shell.as_str().contains(&needle)
    }

    fn render_table_empty(
        &self,
        title: &'static str,
        body: &'static str,
        no_variables: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        v_flex()
            .w_full()
            .items_center()
            .justify_center()
            .gap_3()
            .py_8()
            .px_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(44.))
                    .rounded_full()
                    .bg(theme.secondary)
                    .text_color(theme.secondary_foreground)
                    .text_lg()
                    .font_bold()
                    .child("{}"),
            )
            .child(div().text_base().font_bold().child(title))
            .child(
                div()
                    .max_w(px(460.))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .text_center()
                    .child(body),
            )
            .when(no_variables, |el| {
                el.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("empty-add")
                                .primary()
                                .label("Add variable")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_editor_new(window, cx)
                                })),
                        )
                        .child(
                            Button::new("empty-import")
                                .outline()
                                .label("Import from startup files")
                                .on_click(cx.listener(|this, _, _, cx| this.open_import(cx))),
                        ),
                )
            })
            .when(!no_variables, |el| {
                el.child(
                    Button::new("empty-clear-filters")
                        .outline()
                        .label("Clear filters")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.filter = Filter::All;
                            this.clear_search(window, cx);
                        })),
                )
            })
            .into_any_element()
    }

    fn render_variable_row(
        &self,
        idx: usize,
        shell: ShellId,
        var: Variable,
        shared_overridden: bool,
        theme: &KitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let masked = var.secret && self.settings.mask_secrets;
        let shown_value = match var.operation {
            Operation::Unset => "— (removed from new shells)".to_string(),
            _ if masked => "••••••••".to_string(),
            _ if var.value.is_empty() => "(empty)".to_string(),
            _ => var.value.replace('\n', "↵").replace('\r', ""),
        };
        let value_color = if var.operation == Operation::Unset || masked {
            theme.muted_foreground
        } else {
            theme.foreground
        };

        let id_toggle = var.id.clone();
        let id_click = var.id.clone();
        let id_edit = var.id.clone();
        let id_override = var.id.clone();
        let can_override = var.scope.is_all() && !shared_overridden;

        let scope_text = if var.scope.is_all() {
            if shared_overridden {
                "Overridden".to_string()
            } else {
                "Shared".to_string()
            }
        } else {
            match &var.scope {
                Scope::Shells { shells } if shells.len() == 1 && shells.contains(&shell) => {
                    "Override".to_string()
                }
                Scope::Shells { shells } => format!("{} shells", shells.len()),
                Scope::All => "Shared".to_string(),
            }
        };
        let scope_color = if var.scope.is_all() && shared_overridden {
            theme.muted_foreground
        } else if !var.scope.is_all() {
            theme.info
        } else {
            theme.muted_foreground
        };
        let mono = theme.mono_font_family.clone();

        h_flex()
            .id(("var-row", idx))
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .when(!var.enabled, |el| el.opacity(0.6))
            .hover(|s| s.bg(theme.secondary))
            .on_click(
                cx.listener(move |this, _, window, cx| {
                    this.open_editor_edit(&id_click, window, cx)
                }),
            )
            .child(
                div().w(px(34.)).flex_shrink_0().child(
                    Checkbox::new(("var-enabled", idx))
                        .checked(var.enabled)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            // The checkbox sits inside a clickable row; do not also open the editor.
                            cx.stop_propagation();
                            this.toggle_variable_enabled(&id_toggle, *checked, cx)
                        })),
                ),
            )
            .child(
                v_flex()
                    .w(px(170.))
                    .flex_shrink_0()
                    .gap_0()
                    .child(
                        h_flex().gap_2().items_center().child(
                            div()
                                .font_family(mono.clone())
                                .text_sm()
                                .font_bold()
                                .truncate()
                                .child(var.name.clone()),
                        ),
                    )
                    .when(!var.description.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(var.description.clone()),
                        )
                    })
                    .when(var.secret, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.warning)
                                .child("secret · plaintext on disk"),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(mono.clone())
                    .text_sm()
                    .text_color(value_color)
                    .truncate()
                    .child(shown_value),
            )
            .child(
                div()
                    .w(px(78.))
                    .flex_shrink_0()
                    .child(op_pill(var.operation, theme)),
            )
            .child(
                div()
                    .w(px(104.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(scope_color)
                    .child(scope_text),
            )
            .child(
                div()
                    .w(px(136.))
                    .flex_shrink_0()
                    .flex()
                    .gap_1()
                    .justify_end()
                    .child(
                        Button::new(("row-edit", idx))
                            .ghost()
                            .xsmall()
                            .label("Edit")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_editor_edit(&id_edit, window, cx)
                            })),
                    )
                    .when(can_override, |el| {
                        el.child(
                            Button::new(("row-override", idx))
                                .ghost()
                                .xsmall()
                                .label("Override")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    // Keep the row's own edit handler from firing for this nested button.
                                    cx.stop_propagation();
                                    this.open_editor_override(&id_override, shell, window, cx)
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_onboarding(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let default_shell = self.default_shell;
        let detection = self.detection.clone();

        let mut rows = v_flex().gap_2();
        for (idx, det) in detection.into_iter().enumerate() {
            let shell = det.shell;
            let defaults = self.default_targets_for(shell);
            let default_text = defaults
                .iter()
                .map(|p| display_path(p))
                .collect::<Vec<_>>()
                .join(", ");
            let current = default_shell == Some(shell);
            rows = rows.child(
                h_flex()
                    .id(("onboarding-shell", idx))
                    .gap_3()
                    .items_center()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(monogram(shell, &theme))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_bold().child(shell.display_name()))
                                    .child(status_pill(det.installed, &theme))
                                    .when(current, |el| {
                                        el.child(pill(
                                            "current shell",
                                            theme.secondary,
                                            theme.primary,
                                            theme.radius,
                                        ))
                                    }),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                if default_text.is_empty() {
                                    "No default startup file; targets can be chosen after adding."
                                        .to_string()
                                } else {
                                    format!("Default startup target: {default_text}")
                                },
                            )),
                    )
                    .child(
                        Button::new(("onboarding-setup", idx))
                            .when(det.installed, |b| b.primary())
                            .when(!det.installed, |b| b.outline())
                            .small()
                            .label(if det.installed {
                                format!("Set up {}", shell.display_name())
                            } else {
                                "Configure anyway".to_string()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.add_shell(shell, cx))),
                    ),
            );
        }

        v_flex()
            .id("onboarding-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .px_8()
            .py_6()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(820.))
                    .gap_4()
                    .child(div().text_2xl().font_bold().child("Your shell environment, under control."))
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            "Environ updates the startup files of the shells you choose. After you apply changes, it can open a fresh terminal for each changed shell so the new environment is loaded. Shells that are already open keep their current environment.",
                        ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.secondary)
                            .text_xs()
                            .child(
                                div().font_bold().child("How it works"),
                            )
                            .child(
                                div().text_color(theme.muted_foreground).child(
                                    "Environ stores variables in a library, generates one snippet per shell, and adds a single marked loader block to each selected startup file. Existing lines are left alone, and you review every diff before anything is written.",
                                ),
                            ),
                    )
                    .child(rows)
                    .child(
                        div().text_xs().text_color(theme.muted_foreground).child(
                            "All eleven supported shells are included: bash, zsh, fish, sh/dash, ksh, tcsh, csh, PowerShell, Nushell, Elvish, and Xonsh.",
                        ),
                    ),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------------
    // History, settings, about
    // ------------------------------------------------------------------

    fn render_history(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let history = self.history.clone();
        let mut list = v_flex().gap_2();
        if history.is_empty() {
            list = list.child(
                v_flex()
                    .gap_2()
                    .p_5()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(div().text_sm().font_bold().child("No backups yet"))
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            "Every apply creates a transaction backup first. After your first apply, completed transactions appear here and can be restored through the normal review-and-apply flow.",
                        ),
                    ),
            );
        } else {
            for (idx, txn) in history.into_iter().enumerate() {
                let txn_id = txn.transaction_id.clone();
                list = list.child(
                    h_flex()
                        .id(("history-row", idx))
                        .gap_4()
                        .items_center()
                        .p_4()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    h_flex().gap_2().items_center().child(
                                        div().text_sm().font_bold().child(format!(
                                            "Transaction {}",
                                            &txn.transaction_id[..txn.transaction_id.len().min(13)]
                                        )),
                                    ),
                                )
                                .child(
                                    div().text_xs().text_color(theme.muted_foreground).child(format!(
                                        "{} · {}",
                                        txn.created_at,
                                        history_summary(&txn.summary, &txn.changed_shells)
                                    )),
                                )
                                .child(format!(
                                    "{} file(s) recorded in backup · created {} · updated {} · removed {} variables",
                                    txn.file_count,
                                    txn.summary.files_created,
                                    txn.summary.files_changed.saturating_sub(txn.summary.files_created),
                                    txn.summary.removed_variables
                                )),
                        )
                        .child(
                            Button::new(("history-restore", idx))
                                .outline()
                                .small()
                                .label("Restore…")
                                .on_click(cx.listener(move |this, _, _, cx| this.restore_transaction(&txn_id, cx))),
                        ),
                );
            }
        }

        v_flex()
            .id("history-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_sm().font_bold().child("History & backups"))
                    .child(
                        div().text_xs().text_color(theme.muted_foreground).child(
                            "Restoring builds a new previewed transaction whose desired files and library come from the backup's before-state. Current external edits still trigger conflict checks.",
                        ),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn setting_row(
        &self,
        id: &'static str,
        which: &'static str,
        title: &'static str,
        description: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .gap_3()
            .items_start()
            .py_2()
            .child(
                div()
                    .pt_1()
                    .child(Checkbox::new(id).checked(checked).on_change(cx.listener(
                        move |this, value, _, cx| this.save_setting_toggle(which, *value, cx),
                    ))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child(div().text_sm().child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(description),
                    ),
            )
            .into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let settings = self.settings.clone();
        let paths = self.service.paths().clone();
        let launcher = self.launcher_status.clone();

        let mut appearance_buttons = h_flex().gap_2();
        for (idx, pref) in [
            environ_core::ThemeMode::System,
            environ_core::ThemeMode::Light,
            environ_core::ThemeMode::Dark,
        ]
        .into_iter()
        .enumerate()
        {
            let selected = settings.theme == pref;
            appearance_buttons = appearance_buttons.child(
                Button::new(("theme-choice", idx))
                    .small()
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.outline())
                    .label(pref.label())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_theme(pref, window, cx)),
                    ),
            );
        }

        let mut retention_buttons = h_flex().gap_2();
        for (idx, keep) in [10usize, 20, 50].into_iter().enumerate() {
            let selected = settings.backup_retention == keep;
            retention_buttons = retention_buttons.child(
                Button::new(("retention-choice", idx))
                    .small()
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.outline())
                    .label(format!("{keep} backups"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_backup_retention(keep, cx)),
                    ),
            );
        }

        let launcher_text = match &launcher.xdg_terminal_exec {
            Some(path) => format!("xdg-terminal-exec: {}", path.display()),
            None => "xdg-terminal-exec was not found on PATH.".to_string(),
        };
        let terminals_text = if launcher.terminals.is_empty() {
            "No supported terminal emulator was found in the fallback table.".to_string()
        } else {
            format!("Fallback terminals: {}", launcher.terminals.join(", "))
        };

        let data_rows: [(&'static str, String); 5] = [
            ("Config directory", paths.config_dir.display().to_string()),
            ("State file", paths.state_file.display().to_string()),
            (
                "Generated snippets",
                paths.generated_dir.display().to_string(),
            ),
            ("Backups", paths.backups_dir.display().to_string()),
            (
                "Pending restarts",
                paths.pending_restarts_file.display().to_string(),
            ),
        ];

        v_flex()
            .id("settings-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .gap_4()
            .child(
                v_flex()
                    .gap_3()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(section_label("APPEARANCE", &theme))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .justify_between()
                            .child(
                                v_flex().gap_1().child(div().text_sm().child("Theme")).child(
                                    div().text_xs().text_color(theme.muted_foreground).child(
                                        "Follow the system appearance, or force light or dark. All colors come from GPUI Kit theme tokens.",
                                    ),
                                ),
                            )
                            .child(appearance_buttons),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(section_label("BEHAVIOR", &theme))
                    .child(self.setting_row(
                        "setting-prompt-restart",
                        "prompt_restart",
                        "Prompt to restart shells after applying",
                        "Shows the Restart now / Restart later prompt for every changed installed shell. When off, changed shells are still marked Restart pending.",
                        settings.prompt_restart,
                        cx,
                    ))
                    .child(self.setting_row(
                        "setting-review-before-apply",
                        "review_before_apply",
                        "Review changes before applying",
                        "Keep the diff preview as the default apply path. Auto-apply shortcuts stay disabled while this is on.",
                        settings.review_before_apply,
                        cx,
                    ))
                    .child(self.setting_row(
                        "setting-mask-secrets",
                        "mask_secrets",
                        "Mask secret values",
                        "Secret variables show •••••••• in the table and editor. Startup files still contain plaintext values.",
                        settings.mask_secrets,
                        cx,
                    ))
                    .child(self.setting_row(
                        "setting-confirm-delete",
                        "confirm_delete",
                        "Confirm before deleting a variable",
                        "Deleting removes the variable from the draft; it takes effect only after you review and apply.",
                        settings.confirm_delete,
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .justify_between()
                            .pt_2()
                            .child(
                                v_flex().gap_1().child(div().text_sm().child("Backup retention")).child(
                                    div().text_xs().text_color(theme.muted_foreground).child(
                                        "Older completed transaction backups are pruned after a successful apply.",
                                    ),
                                ),
                            )
                            .child(retention_buttons),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(section_label("RESTART LAUNCHER", &theme))
                    .child(div().text_sm().child(launcher_text))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(terminals_text))
                    .child(
                        div().text_xs().text_color(theme.muted_foreground).child(
                            "Restart now opens a new terminal window with the selected shell. It never injects into, signals, or closes existing terminals.",
                        ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(section_label("DATA LOCATIONS", &theme))
                    .children(data_rows.into_iter().map(|(label, path)| {
                        h_flex().gap_2().items_start().child(
                            div().w(px(150.)).flex_shrink_0().text_xs().text_color(theme.muted_foreground).child(label),
                        ).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .child(path),
                        )
                    })),
            )
            .into_any_element()
    }

    fn render_about(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let shells: Vec<ShellId> = ShellId::ALL.to_vec();
        v_flex()
            .id("about-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .p_6()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(820.))
                    .gap_4()
                    .child(div().text_2xl().font_bold().child(format!("Environ {APP_VERSION}")))
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            "A Linux desktop environment manager for every major shell, built with Rust, GPUI, and GPUI Kit 1.1.0. All data stays on this computer: there is no telemetry, no network access, and no cloud sync.",
                        ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .p_4()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(section_label("SUPPORTED SHELLS — ALL INCLUDED IN V1.0", &theme))
                            .child(
                                h_flex().flex_wrap().gap_2().children(shells.into_iter().map(|shell| {
                                    pill(
                                        format!("{} · {}", shell.display_name(), if self.is_installed(shell) { "installed" } else { "not detected" }),
                                        theme.secondary,
                                        if self.is_installed(shell) { theme.success } else { theme.muted_foreground },
                                        theme.radius,
                                    )
                                })),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .p_4()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(section_label("HOW CHANGES ARE APPLIED", &theme))
                            .child(
                                div().text_sm().child(
                                    "Variables are stored in a canonical library. Each enabled shell gets a generated snippet and one marked loader block in its selected startup file(s). Apply verifies file fingerprints, backs up every affected file, writes atomically, and commits state last. Any failure rolls back.",
                                ),
                            )
                            .child(
                                div().text_sm().child(
                                    "Restart now opens a fresh terminal window per selected changed shell using fixed, adapter-owned arguments. It never closes, signals, or types into existing terminals. Restart later keeps a reminder until you restart or dismiss it.",
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .p_4()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(section_label("CREDITS & LICENSE", &theme))
                            .child(div().text_sm().child(
                                "Environ is source-available under the MITNC-1.0 license (MIT + no Claude) · github.com/yehoshu1/environ",
                            ))
                            .child(
                                div().text_xs().text_color(theme.muted_foreground).child(
                                    "Built with Rust 1.100+, GPUI, and GPUI Kit 1.1.0 (Apache-2.0). Shell snippets are validated against live bash, zsh, fish, dash, ksh, mksh, tcsh, csh, PowerShell, Nushell, Elvish, and Xonsh sessions.",
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------------
    // Overlay dispatch and frame
    // ------------------------------------------------------------------

    fn render_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.overlay {
            Overlay::Editor => self.render_editor_overlay(cx).into_any_element(),
            Overlay::Preview => self.render_preview_overlay(cx).into_any_element(),
            Overlay::Restart => self.render_restart_overlay(cx).into_any_element(),
            Overlay::Import => self.render_import_overlay(cx).into_any_element(),
            Overlay::Targets => self.render_targets_overlay(cx).into_any_element(),
            Overlay::ConfirmDelete => self.render_delete_overlay(cx).into_any_element(),
            Overlay::AddShell => self.render_add_shell_overlay(cx).into_any_element(),
            Overlay::None => div().into_any_element(),
        }
    }

    fn overlay_frame(
        &self,
        title: impl Into<SharedString>,
        subtitle: Option<String>,
        width: f32,
        body: AnyElement,
        footer: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        div()
            .id("overlay-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.45))
            .on_click(|_, _, _| {})
            .child(
                v_flex()
                    .w(px(width))
                    .max_h(px(760.))
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .gap_1()
                            .px_5()
                            .pt_4()
                            .pb_3()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(div().text_lg().font_bold().child(title.into()))
                            .when(subtitle.is_some(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(subtitle.unwrap_or_default()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("overlay-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_5()
                            .child(body),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .px_5()
                            .py_3()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(footer),
                    ),
            )
            .into_any_element()
    }

    // ------------------------------------------------------------------
    // Editor overlay
    // ------------------------------------------------------------------

    fn render_editor_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(ed) = self.editor.clone() else {
            return self.overlay_frame(
                "Variable editor",
                None,
                600.,
                div().child("No variable selected.").into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .child(
                        Button::new("editor-close-empty")
                            .label("Close")
                            .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
                    )
                    .into_any_element(),
                cx,
            );
        };
        let draft = self.editor_draft(cx);
        let diagnostics = self.editor_diagnostics(cx);
        let preview_lines = self.editor_preview_lines(cx);
        let suggestions: Vec<&'static catalog::KnownVariable> = catalog::suggestions(&draft.name)
            .into_iter()
            .filter(|k| k.name != draft.name)
            .take(8)
            .collect();

        let title = match &ed.mode {
            EditorMode::New if ed.is_override && ed.from_shell.is_some() => format!(
                "Override {} in {}",
                if draft.name.is_empty() {
                    "variable"
                } else {
                    draft.name.as_str()
                },
                ed.from_shell.map(|s| s.display_name()).unwrap_or("shell")
            ),
            EditorMode::New => "Add variable".to_string(),
            EditorMode::Edit(_) => format!(
                "Edit {}",
                if draft.name.is_empty() {
                    "variable"
                } else {
                    draft.name.as_str()
                }
            ),
        };
        let subtitle = "Changes stay in the draft until you review and apply them. Nothing is written from this editor.".to_string();

        let mut body = v_flex().gap_4();

        // Name + catalog suggestions
        let mut name_block = v_flex().gap_2().w_full().child(form_field(
            "NAME",
            Input::new(&self.editor_name).id("editor-name").w_full(),
            &theme,
        ));
        if !suggestions.is_empty() {
            let mut chips = h_flex().flex_wrap().gap_2();
            for (idx, known) in suggestions.into_iter().enumerate() {
                let name = known.name;
                chips = chips.child(
                    Button::new(("editor-suggestion", idx))
                        .ghost()
                        .xsmall()
                        .label(name)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.fill_editor_name(name, window, cx)
                        })),
                );
            }
            name_block = name_block.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Suggestions"),
                    )
                    .child(chips),
            );
        }
        body = body.child(name_block);

        // Operation selector
        let mut op_buttons = h_flex().gap_2();
        for op in Operation::ALL {
            let selected = ed.operation == op;
            op_buttons = op_buttons.child(
                Button::new(("editor-op", op as usize))
                    .small()
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.outline())
                    .label(op.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.set_editor_operation(op, cx))),
            );
        }
        body = body.child(form_field(
            "OPERATION",
            v_flex().gap_2().w_full().child(op_buttons).child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(ed.operation.description()),
            ),
            &theme,
        ));

        // Value
        if ed.operation.needs_value() {
            let placeholder_hint = match ed.operation {
                Operation::Set => {
                    "Exact value. Quotes, $, backslashes, newlines and Unicode are allowed and safely quoted."
                }
                Operation::Prepend => {
                    "Path entry or colon-separated entries to place before the inherited value, e.g. ~/.local/bin"
                }
                Operation::Append => {
                    "Path entry or colon-separated entries to place after the inherited value, e.g. ~/.local/bin"
                }
                Operation::Unset => "",
            };
            body = body.child(
                v_flex()
                    .gap_1()
                    .w_full()
                    .child(form_field(
                        "VALUE",
                        Input::new(&self.editor_value).id("editor-value").w_full(),
                        &theme,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(placeholder_hint),
                    ),
            );
        } else {
            body = body.child(
                v_flex()
                    .gap_1()
                    .w_full()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(theme.secondary)
                    .child(div().text_sm().child("Unset removes this variable from new shells."))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(
                        "This does not change any shell that is already running. Use it when an inherited value from the desktop session or a parent shell should be removed.",
                    )),
            );
        }

        // Scope
        let scope_choices = h_flex()
            .gap_2()
            .child(
                Button::new("editor-scope-all")
                    .small()
                    .when(ed.scope_all, |b| b.primary())
                    .when(!ed.scope_all, |b| b.outline())
                    .label("All integrated shells")
                    .on_click(cx.listener(|this, _, _, cx| this.set_editor_scope_all(true, cx))),
            )
            .child(
                Button::new("editor-scope-selected")
                    .small()
                    .when(!ed.scope_all, |b| b.primary())
                    .when(ed.scope_all, |b| b.outline())
                    .label("Only selected shells")
                    .on_click(cx.listener(|this, _, _, cx| this.set_editor_scope_all(false, cx))),
            );
        let mut scope_block = v_flex().gap_2().w_full().child(scope_choices);
        if !ed.scope_all {
            let mut choices: Vec<ShellId> = self.working.enabled_shells();
            if choices.is_empty() {
                choices = ShellId::ALL.to_vec();
            }
            let mut checkboxes = h_flex().flex_wrap().gap_3();
            for (idx, shell) in choices.into_iter().enumerate() {
                checkboxes = checkboxes.child(
                    Checkbox::new(("editor-scope-shell", idx))
                        .label(shell.display_name().to_string())
                        .checked(ed.scope_shells.contains(&shell))
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.toggle_editor_scope_shell(shell, *checked, cx)
                        })),
                );
            }
            scope_block = scope_block.child(checkboxes).child(
                div().text_xs().text_color(theme.muted_foreground).child(
                    "A shell-specific definition overrides a shared variable with the same name for those shells.",
                ),
            );
        }
        body = body.child(form_field("APPLIES TO", scope_block, &theme));

        // Description + flags
        body = body.child(form_field(
            "DESCRIPTION (OPTIONAL)",
            Input::new(&self.editor_description)
                .id("editor-description")
                .w_full(),
            &theme,
        ));
        body = body.child(
            h_flex()
                .gap_6()
                .items_center()
                .child(
                    Checkbox::new("editor-secret")
                        .label("Secret (mask in the app)")
                        .checked(ed.secret)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.set_editor_flag("secret", *checked, cx)
                        })),
                )
                .child(
                    Checkbox::new("editor-enabled")
                        .label("Enabled")
                        .checked(ed.enabled)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.set_editor_flag("enabled", *checked, cx)
                        })),
                ),
        );

        // Validation + visibility note
        if let Some(error) = &ed.error {
            body = body.child(
                div()
                    .w_full()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.danger)
                    .text_sm()
                    .text_color(theme.danger)
                    .child(error.clone()),
            );
        }
        let shown_diags: Vec<DiagnosticLite> = diagnostics
            .iter()
            .take(4)
            .map(|d| DiagnosticLite {
                severity: d.severity,
                text: d.message.clone(),
                hint: d.hint.clone(),
            })
            .collect();
        if !shown_diags.is_empty() {
            let mut diag_box = v_flex().gap_1().w_full();
            for d in shown_diags {
                let color = match d.severity {
                    Severity::Error => theme.danger,
                    Severity::Warning => theme.warning,
                    Severity::Info => theme.info,
                };
                let prefix = match d.severity {
                    Severity::Error => "Error: ",
                    Severity::Warning => "Warning: ",
                    Severity::Info => "Note: ",
                };
                diag_box = diag_box.child(div().text_xs().text_color(color).child(format!(
                    "{prefix}{}{}",
                    d.text,
                    d.hint.map(|h| format!(" — {h}")).unwrap_or_default()
                )));
            }
            body = body.child(diag_box);
        }
        if ed.secret {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.warning)
                    .child("Shell startup files store values as plaintext. Masking only hides the value in this app. For real credentials, use a dedicated secret manager."),
            );
        }

        // Live generated snippet preview
        let mut snippet_box = v_flex()
            .gap_2()
            .w_full()
            .p_3()
            .rounded(theme.radius)
            .bg(theme.secondary);
        snippet_box = snippet_box.child(
            div()
                .text_xs()
                .font_bold()
                .text_color(theme.muted_foreground)
                .child("GENERATED SNIPPET PREVIEW"),
        );
        if preview_lines.is_empty() {
            snippet_box = snippet_box.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Enter a valid variable name to preview the exact shell code."),
            );
        } else {
            for (shell, lines) in preview_lines.into_iter().take(5) {
                snippet_box = snippet_box.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_bold()
                                .child(shell.display_name().to_string()),
                        )
                        .children(lines.into_iter().map(|line| {
                            code_line(line, theme.foreground, theme.mono_font_family.clone())
                        })),
                );
            }
        }
        body = body.child(snippet_box);

        // Footer
        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(div().flex_1());
        if let EditorMode::Edit(id) = &ed.mode {
            let id = id.clone();
            footer = footer.child(
                Button::new("editor-delete")
                    .danger()
                    .outline()
                    .label("Delete…")
                    .on_click(cx.listener(move |this, _, _, cx| this.request_delete(&id, cx))),
            );
        }
        footer = footer
            .child(
                Button::new("editor-cancel")
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.overlay = Overlay::None;
                        this.editor = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("editor-save")
                    .primary()
                    .label("Save to draft")
                    .on_click(cx.listener(|this, _, _, cx| this.save_editor(cx))),
            );

        self.overlay_frame(
            title,
            Some(subtitle),
            720.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Preview & apply overlay
    // ------------------------------------------------------------------

    fn render_preview_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(preview) = self.preview.clone() else {
            return div().into_any_element();
        };
        let plan = preview.plan.clone();
        let reveal = preview.reveal_secrets;
        let secret_values: Vec<String> = if reveal {
            Vec::new()
        } else {
            self.working
                .variables
                .iter()
                .filter(|v| v.secret && v.value.len() >= 2)
                .map(|v| v.value.clone())
                .collect()
        };
        let has_secrets = self
            .working
            .variables
            .iter()
            .any(|v| v.secret && !v.value.is_empty());

        let title = "Review changes";
        let subtitle = summary_text(&plan.summary, &plan.changed_shells);

        let mut body = v_flex().gap_3().w_full();

        if let Some(error) = &preview.error {
            body = body.child(
                v_flex()
                    .gap_1()
                    .w_full()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.danger)
                    .child(div().text_sm().font_bold().text_color(theme.danger).child("Apply was not completed"))
                    .child(div().text_xs().child(error.clone()))
                    .when(!preview.conflict_files.is_empty(), |el| {
                        el.child(
                            div().text_xs().text_color(theme.muted_foreground).child(
                                "Reload reads the new disk state, keeps your draft edits, and rebuilds the preview. Nothing is overwritten without a fresh review.",
                            ),
                        )
                    }),
            );
        }

        if !plan.diagnostics.is_empty() {
            let mut diag_box = v_flex()
                .gap_1()
                .w_full()
                .p_3()
                .rounded(theme.radius)
                .bg(theme.secondary);
            diag_box = diag_box.child(
                div()
                    .text_xs()
                    .font_bold()
                    .text_color(theme.muted_foreground)
                    .child("VALIDATION"),
            );
            for d in plan.diagnostics.iter().take(8) {
                let color = match d.severity {
                    Severity::Error => theme.danger,
                    Severity::Warning => theme.warning,
                    Severity::Info => theme.info,
                };
                let prefix = match d.severity {
                    Severity::Error => "Error: ",
                    Severity::Warning => "Warning: ",
                    Severity::Info => "Note: ",
                };
                diag_box = diag_box.child(
                    div()
                        .text_xs()
                        .text_color(color)
                        .child(format!("{prefix}{}", d.message)),
                );
            }
            if plan.diagnostics.len() > 8 {
                diag_box =
                    diag_box.child(div().text_xs().text_color(theme.muted_foreground).child(
                        format!("… and {} more diagnostic(s)", plan.diagnostics.len() - 8),
                    ));
            }
            body = body.child(diag_box);
        }

        let stats = format!(
            "{} file(s) affected · {} created · {} deleted · base revision {} → {}",
            plan.files.len(),
            plan.summary.files_created,
            plan.summary.files_deleted,
            plan.base_revision,
            plan.new_revision
        );
        let mut meta_row = h_flex()
            .gap_3()
            .items_center()
            .justify_between()
            .w_full()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(stats),
            );
        if has_secrets {
            meta_row = meta_row.child(
                Button::new("preview-toggle-secrets")
                    .outline()
                    .xsmall()
                    .label(if reveal {
                        "Hide secret values"
                    } else {
                        "Reveal secret values"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_reveal_secrets(cx))),
            );
        }
        body = body.child(meta_row);

        if plan.files.is_empty() {
            body = body.child(
                div()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .text_sm()
                    .child("No startup file content changes. Applying only updates the stored library metadata (descriptions, secret flags, scopes, or enabled state)."),
            );
        }

        for (idx, file) in plan.files.iter().enumerate() {
            let masked_lines: Vec<(String, bool, bool)> = {
                let mut out = Vec::new();
                let mut lines = file.diff.lines();
                for _ in 0..2 {
                    if let Some(header) = lines.next() {
                        let mut text = header.to_string();
                        for secret in &secret_values {
                            text = text.replace(secret, "••••••••");
                        }
                        out.push((text, false, false));
                    }
                }
                for line in lines {
                    let is_add = line.starts_with('+');
                    let is_del = line.starts_with('-');
                    if !is_add && !is_del {
                        continue;
                    }
                    let mut text = line.to_string();
                    for secret in &secret_values {
                        text = text.replace(secret, "••••••••");
                    }
                    out.push((text, is_add, is_del));
                }
                out
            };
            let mut diff_box = v_flex().gap_0().w_full();
            if masked_lines.is_empty() {
                diff_box = diff_box.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("(no textual changes)"),
                );
            } else {
                for (line, is_add, is_del) in masked_lines {
                    let color = if is_add {
                        theme.success
                    } else if is_del {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    };
                    diff_box =
                        diff_box.child(code_line(line, color, theme.mono_font_family.clone()));
                }
            }

            let kind_label = file_kind_label(file.kind);
            let mut file_header = h_flex()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .bg(theme.secondary)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .font_bold()
                        .truncate()
                        .child(display_path(&file.path)),
                )
                .child(pill(
                    kind_label,
                    theme.background,
                    theme.muted_foreground,
                    theme.radius,
                ));
            if file.is_delete() {
                file_header =
                    file_header.child(pill("delete", theme.background, theme.danger, theme.radius));
            }

            body = body.child(
                v_flex()
                    .id(("preview-file", idx))
                    .w_full()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .child(file_header)
                    .child(div().w_full().p_3().child(diff_box)),
            );
        }

        // Footer
        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(
            div().text_xs().text_color(theme.muted_foreground).child(
                "Existing terminal sessions are not changed. After applying you can restart changed shells.",
            ),
        );
        footer = footer.child(div().flex_1());
        footer = footer.child(
            Button::new("preview-cancel")
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
        );
        if !preview.conflict_files.is_empty() {
            footer = footer.child(
                Button::new("preview-reload")
                    .primary()
                    .label("Reload and rebuild preview")
                    .on_click(cx.listener(|this, _, _, cx| this.reload_preview_after_conflict(cx))),
            );
        } else {
            footer = footer.child(
                Button::new("preview-apply")
                    .primary()
                    .label(if preview.applying {
                        "Applying…"
                    } else {
                        "Apply changes"
                    })
                    .disabled(!plan.can_apply() || preview.applying)
                    .on_click(cx.listener(|this, _, window, cx| this.apply_preview(window, cx))),
            );
        }

        self.overlay_frame(
            title,
            Some(subtitle),
            900.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Restart prompt overlay
    // ------------------------------------------------------------------

    fn restart_all_done(&self, r: &RestartPromptState) -> bool {
        !r.selected.is_empty()
            && r.selected
                .iter()
                .all(|s| matches!(r.results.get(s), Some(RestartOutcome::Success(_))))
    }

    fn render_restart_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(r) = self.restart.clone() else {
            return div().into_any_element();
        };
        let all_done = self.restart_all_done(&r);
        let title = if !r.attempted && r.from_apply {
            "Changes applied — restart your shells?"
        } else if all_done {
            "Shells restarted"
        } else {
            "Restart shells"
        };
        let subtitle = if !r.attempted && r.from_apply {
            Some(
                "Choose which shells to restart now, or choose Restart later to keep a reminder."
                    .to_string(),
            )
        } else if r.attempted {
            Some(
                "Results for this attempt. Shells that failed stay in the pending list."
                    .to_string(),
            )
        } else {
            Some("These shells are waiting for a restart. Restarting opens a fresh terminal window; existing terminals are not changed.".to_string())
        };

        let mut body = v_flex().gap_3().w_full();
        body = body.child(
            div().text_sm().child(
                "New terminals use the updated environment. Restart now opens a fresh terminal window for each selected shell. Terminals that are already open are not changed.",
            ),
        );

        for (idx, shell) in r.shells.iter().copied().enumerate() {
            let selected = r.selected.contains(&shell);
            let plan_preview = self
                .service
                .plan_launch(shell, self.working.targets(shell))
                .map(|p| p.display_command)
                .unwrap_or_else(|e| format!("Unavailable: {e}"));
            let mut row = v_flex()
                .id(("restart-row", idx))
                .gap_1()
                .w_full()
                .p_3()
                .rounded(theme.radius)
                .border_1()
                .border_color(if selected {
                    theme.primary
                } else {
                    theme.border
                })
                .child(
                    Checkbox::new(("restart-shell", idx))
                        .label(shell.display_name().to_string())
                        .checked(selected)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.toggle_restart_shell(shell, *checked, cx)
                        })),
                )
                .child(
                    div()
                        .ml(px(24.))
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("Opens: {plan_preview}")),
                );

            if let Some(outcome) = r.results.get(&shell) {
                match outcome {
                    RestartOutcome::Success(msg) => {
                        row = row.child(
                            div()
                                .ml(px(24.))
                                .text_xs()
                                .text_color(theme.success)
                                .child(format!("✓ {msg}")),
                        );
                    }
                    RestartOutcome::Failure { message, hint } => {
                        row = row.child(
                            div()
                                .ml(px(24.))
                                .text_xs()
                                .text_color(theme.danger)
                                .child(format!("Error: {message}")),
                        );
                        row = row.child(
                            h_flex()
                                .ml(px(24.))
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("Manual reload: {hint}")),
                                )
                                .child(
                                    Button::new(("restart-copy-hint", idx))
                                        .ghost()
                                        .xsmall()
                                        .label("Copy hint")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.copy_reload_command(shell, cx)
                                        })),
                                ),
                        );
                    }
                }
            }
            body = body.child(row);
        }

        for shell in r.uninstalled.iter().copied() {
            body = body.child(
                div()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{} was also updated, but it is not installed — open a new session after installing it.",
                        shell.display_name()
                    )),
            );
        }

        let later_label = if !r.attempted && r.from_apply {
            "Restart later"
        } else {
            "Close"
        };
        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(div().flex_1());
        footer =
            footer.child(Button::new("restart-later").label(later_label).on_click(
                cx.listener(|this, _, window, cx| this.restart_later_or_close(window, cx)),
            ));
        if all_done {
            footer = footer.child(
                Button::new("restart-done")
                    .primary()
                    .label("Done")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.restart_later_or_close(window, cx)),
                    ),
            );
        } else {
            footer = footer.child(
                Button::new("restart-now")
                    .primary()
                    .label(if r.attempted {
                        "Retry restart now"
                    } else {
                        "Restart now"
                    })
                    .disabled(r.selected.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.restart_now(window, cx))),
            );
        }

        self.overlay_frame(
            title,
            subtitle,
            680.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Import overlay
    // ------------------------------------------------------------------

    fn render_import_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (Some(imp), Some(shell)) = (self.import.clone(), self.import_shell) else {
            return div().into_any_element();
        };
        let title = format!("Import variables — {}", shell.display_name());
        let subtitle = Some("A read-only scan of the shell's startup files. Importing copies literal values into the draft; your original lines are never modified.".to_string());

        let mut body = v_flex().gap_3().w_full();
        let scanned = if imp.report.files_scanned.is_empty() {
            format!("No startup files were found for {}.", shell.display_name())
        } else {
            format!(
                "Scanned: {}",
                imp.report
                    .files_scanned
                    .iter()
                    .map(|f| display_path(f))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        body = body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(scanned),
        );
        for warning in &imp.report.warnings {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.warning)
                    .child(warning.clone()),
            );
        }
        if imp.report.entries.is_empty() {
            body = body.child(
                div()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .text_sm()
                    .child("No variable assignments were found in the scanned files."),
            );
        }
        for (idx, entry) in imp.report.entries.iter().enumerate() {
            let is_literal =
                entry.kind == environ_core::DetectedKind::Literal && entry.value.is_some();
            let mut row = h_flex()
                .gap_3()
                .items_start()
                .w_full()
                .p_3()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border);
            if is_literal {
                let checked = imp.selected.contains(&idx);
                let value = entry.value.clone().unwrap_or_default();
                let shown = if looks_secret(&entry.name) {
                    "••••••••".to_string()
                } else {
                    value
                };
                let op_text = match entry.operation {
                    Operation::Unset => "unset".to_string(),
                    _ => format!("= {shown}"),
                };
                row = row.child(
                    Checkbox::new(("import-entry", idx))
                        .checked(checked)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.toggle_import_entry(idx, *checked, cx)
                        })),
                );
                row = row.child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_sm()
                                        .font_bold()
                                        .child(entry.name.clone()),
                                )
                                .child(op_pill(entry.operation, &theme))
                                .when(looks_secret(&entry.name), |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.warning)
                                            .child("looks secret"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(op_text),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}:{}", display_path(&entry.file), entry.line)),
                        ),
                );
            } else {
                row = row.child(div().w(px(18.))).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_sm()
                                        .font_bold()
                                        .text_color(theme.muted_foreground)
                                        .child(entry.name.clone()),
                                )
                                .child(pill(
                                    "dynamic — not importable",
                                    theme.secondary,
                                    theme.muted_foreground,
                                    theme.radius,
                                )),
                        )
                        .child(
                            div()
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(entry.raw.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}:{}", display_path(&entry.file), entry.line)),
                        ),
                );
            }
            body = body.child(row);
        }
        if let Some(warning) = &imp.warning {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.warning)
                    .child(warning.clone()),
            );
        }

        let count = imp.selected.len();
        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(
            div()
                .flex_1()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(
                    "Imported variables are scoped to this shell. You can widen their scope later.",
                ),
        );
        footer = footer.child(
            Button::new("import-cancel")
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.overlay = Overlay::None;
                    this.import = None;
                    this.import_shell = None;
                    cx.notify();
                })),
        );
        footer = footer.child(
            Button::new("import-confirm")
                .primary()
                .label(format!("Import selected ({count})"))
                .disabled(count == 0)
                .on_click(cx.listener(|this, _, _, cx| this.confirm_import(cx))),
        );

        self.overlay_frame(
            title,
            subtitle,
            760.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Startup targets overlay
    // ------------------------------------------------------------------

    fn render_targets_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(shell) = self.targets_shell else {
            return div().into_any_element();
        };
        let targets = self.targets_for(shell);
        let candidates = self
            .detection
            .iter()
            .find(|d| d.shell == shell)
            .map(|d| d.targets.clone())
            .unwrap_or_default();
        let known_paths: BTreeSet<std::path::PathBuf> =
            candidates.iter().map(|c| c.path.clone()).collect();
        let custom: Vec<std::path::PathBuf> = targets
            .iter()
            .filter(|p| !known_paths.contains(*p))
            .cloned()
            .collect();

        let title = format!("Startup targets — {}", shell.display_name());
        let subtitle = Some("Choose which startup files receive Environ's marked loader block. The block is appended at the end of each file and replaced in place on later applies.".to_string());

        let mut body = v_flex().gap_3().w_full();
        if targets.is_empty() {
            body = body.child(
                div()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.warning)
                    .text_xs()
                    .text_color(theme.warning)
                    .child("Select at least one startup file, or disable this shell below."),
            );
        }
        for (idx, cand) in candidates.iter().enumerate() {
            let path = cand.path.clone();
            let checked = targets.contains(&path);
            let path_for_toggle = path.clone();
            body = body.child(
                h_flex()
                    .id(("target-cand", idx))
                    .gap_3()
                    .items_start()
                    .w_full()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(if checked { theme.primary } else { theme.border })
                    .child(
                        div().pt_1().child(
                            Checkbox::new(("target-check", idx))
                                .checked(checked)
                                .on_change(cx.listener(move |this, value, _, cx| {
                                    this.toggle_target(shell, path_for_toggle.clone(), *value, cx)
                                })),
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_bold().child(cand.label.clone()))
                                    .when(cand.default, |el| {
                                        el.child(pill(
                                            "default",
                                            theme.secondary,
                                            theme.primary,
                                            theme.radius,
                                        ))
                                    })
                                    .when(cand.login_only, |el| {
                                        el.child(pill(
                                            "login only",
                                            theme.secondary,
                                            theme.warning,
                                            theme.radius,
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(path.display().to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(cand.description.clone()),
                            ),
                    ),
            );
        }
        for (idx, path) in custom.iter().enumerate() {
            let path_for_toggle = path.clone();
            body = body.child(
                h_flex()
                    .id(("target-custom", idx))
                    .gap_3()
                    .items_start()
                    .w_full()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.primary)
                    .child(
                        div().pt_1().child(
                            Checkbox::new(("target-custom-check", idx))
                                .checked(true)
                                .on_change(cx.listener(move |this, value, _, cx| {
                                    this.toggle_target(shell, path_for_toggle.clone(), *value, cx)
                                })),
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_bold().child("Custom target"))
                                    .child(pill(
                                        "custom",
                                        theme.secondary,
                                        theme.info,
                                        theme.radius,
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(path.display().to_string()),
                            ),
                    ),
            );
        }

        body = body.child(
            v_flex().gap_2().w_full().pt_2()
                .child(div().text_xs().font_bold().text_color(theme.muted_foreground).child("ADD A CUSTOM STARTUP FILE"))
                .child(
                    h_flex().gap_2().items_center().w_full()
                        .child(div().flex_1().min_w_0().child(Input::new(&self.target_custom_input).id("target-custom-input").w_full()))
                        .child(
                            Button::new("target-add-custom")
                                .outline()
                                .label("Add path")
                                .on_click(cx.listener(move |this, _, window, cx| this.add_custom_target(shell, window, cx))),
                        ),
                )
                .child(div().text_xs().text_color(theme.muted_foreground).child(
                    "The loader is added at the end of the file. If the file is a symlink, Environ updates the symlink's target and keeps the link intact.",
                )),
        );

        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(
            Button::new("targets-disable-shell")
                .danger()
                .outline()
                .label("Disable shell")
                .on_click(cx.listener(move |this, _, _, cx| this.disable_shell(shell, cx))),
        );
        footer = footer.child(div().flex_1());
        footer = footer.child(
            Button::new("targets-done")
                .primary()
                .label("Done")
                .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
        );

        self.overlay_frame(
            title,
            subtitle,
            720.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Delete confirmation overlay
    // ------------------------------------------------------------------

    fn render_delete_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(id) = self.delete_id.clone() else {
            return div().into_any_element();
        };
        let var = self.working.variables.iter().find(|v| v.id == id).cloned();
        let Some(var) = var else {
            return div().into_any_element();
        };
        let overrides = self
            .working
            .variables
            .iter()
            .filter(|v| v.name == var.name && !v.scope.is_all() && v.id != var.id)
            .count();

        let mut body = v_flex().gap_3().w_full();
        body = body.child(
            div()
                .text_sm()
                .child(format!("Remove {} from the draft library?", var.name)),
        );
        body = body.child(
            div().text_sm().text_color(theme.muted_foreground).child(
                "Removing a managed variable stops setting it in new shells. Existing values inherited from your desktop session or parent shell may remain. Use Unset to explicitly remove the value from new shells.",
            ),
        );
        if overrides > 0 {
            body = body.child(
                div().text_xs().text_color(theme.warning).child(format!(
                    "{overrides} shell-specific override(s) with this name will remain as independent variables."
                )),
            );
        }
        body = body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("The actual startup files are only changed when you review and apply."),
        );

        let mut footer = h_flex().w_full().items_center().gap_2();
        footer = footer.child(div().flex_1());
        footer = footer.child(
            Button::new("delete-cancel")
                .label("Cancel")
                .on_click(cx.listener(|this, _, _, cx| this.cancel_delete(cx))),
        );
        footer = footer.child(
            Button::new("delete-confirm")
                .danger()
                .label("Delete variable")
                .on_click(cx.listener(|this, _, _, cx| this.confirm_delete(cx))),
        );

        self.overlay_frame(
            "Remove variable",
            None,
            560.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }

    // ------------------------------------------------------------------
    // Add shell overlay
    // ------------------------------------------------------------------

    fn render_add_shell_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let default_shell = self.default_shell;
        let detection = self.detection.clone();
        let mut body = v_flex().gap_2().w_full();
        body = body.child(
            div().text_xs().text_color(theme.muted_foreground).child(
                "Pick any supported shell. A shell that isn't installed can still be configured for synced dotfiles or a later install.",
            ),
        );
        for (idx, det) in detection.into_iter().enumerate() {
            let shell = det.shell;
            let enabled = self.working.is_enabled(shell);
            let defaults = self.default_targets_for(shell);
            let targets_text = defaults
                .iter()
                .map(|p| display_path(p))
                .collect::<Vec<_>>()
                .join(", ");
            let button = if enabled {
                Button::new(("add-shell-select", idx))
                    .outline()
                    .small()
                    .label("Select")
                    .on_click(cx.listener(move |this, _, _, cx| this.set_active_shell(shell, cx)))
            } else {
                Button::new(("add-shell-add", idx))
                    .primary()
                    .small()
                    .label(format!("Add {}", shell.display_name()))
                    .on_click(cx.listener(move |this, _, _, cx| this.add_shell(shell, cx)))
            };
            body = body.child(
                h_flex()
                    .id(("add-shell-row", idx))
                    .gap_3()
                    .items_center()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .child(monogram(shell, &theme))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_bold().child(shell.display_name()))
                                    .child(status_pill(det.installed, &theme))
                                    .when(enabled, |el| {
                                        el.child(pill(
                                            "integrated",
                                            theme.secondary,
                                            theme.success,
                                            theme.radius,
                                        ))
                                    })
                                    .when(default_shell == Some(shell), |el| {
                                        el.child(pill(
                                            "current shell",
                                            theme.secondary,
                                            theme.primary,
                                            theme.radius,
                                        ))
                                    }),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                if targets_text.is_empty() {
                                    "No default target; choose targets after adding.".to_string()
                                } else {
                                    format!("Default target: {targets_text}")
                                },
                            )),
                    )
                    .child(button),
            );
        }

        let footer = h_flex()
            .w_full()
            .items_center()
            .child(div().flex_1())
            .child(
                Button::new("add-shell-close")
                    .label("Close")
                    .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
            );
        self.overlay_frame(
            "Add shell",
            None,
            700.,
            body.into_any_element(),
            footer.into_any_element(),
            cx,
        )
    }
}

struct DiagnosticLite {
    severity: Severity,
    text: String,
    hint: Option<String>,
}
