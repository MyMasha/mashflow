use super::*;

impl DesktopApp {
    pub(super) fn draw_popups(&mut self, ctx: &egui::Context) {
        let Some(popup) = self.popup.clone() else {
            self.popup_rect = None;
            return;
        };
        let mut close = false;
        let mut action: Option<Action> = None;
        let area = match popup {
            Popup::Filter(pos) => egui::Area::new(egui::Id::new("filter-popup"))
                .fixed_pos(pos)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_width(256.0);
                            if menu_row(
                                ui,
                                &self.i18n.t("CONVERSATION_PANEL$BY_WORKSPACE"),
                                self.prefs.grouped,
                            ) {
                                action = Some(Action::Grouped(true));
                            }
                            if menu_row(
                                ui,
                                &self.i18n.t("CONVERSATION_PANEL$LAYOUT_RECENT_ACTIVITY"),
                                !self.prefs.grouped,
                            ) {
                                action = Some(Action::Grouped(false));
                            }

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);

                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Auto-hide history after (days)",
                                    "Masquer l'historique après (jours)",
                                ))
                                .font(theme::semibold(11.5))
                                .color(TEXT),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                                for (days, label) in [
                                    (1u32, "1j"),
                                    (3, "3j"),
                                    (5, "5j"),
                                    (7, "7j"),
                                    (14, "14j"),
                                    (30, "30j"),
                                    (0, "∞"),
                                ] {
                                    let selected = self.prefs.sidebar_max_days == days;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(label)
                                            .size(11.5)
                                            .color(if selected { BASE } else { TEXT_SOFT }),
                                    )
                                    .fill(if selected { GOLD } else { SURFACE_RAISED })
                                    .corner_radius(6.0);
                                    if ui.add(btn).clicked() {
                                        self.prefs.sidebar_max_days = days;
                                        self.save_prefs();
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(self.tr("Custom:", "Jours :"))
                                        .size(11.5)
                                        .color(MUTED),
                                );
                                if ui.small_button("−").clicked() {
                                    self.prefs.sidebar_max_days =
                                        self.prefs.sidebar_max_days.saturating_sub(1);
                                    self.save_prefs();
                                }
                                let day_txt = if self.prefs.sidebar_max_days == 0 {
                                    self.tr("Unlimited", "Illimité")
                                } else {
                                    format!(
                                        "{} {}",
                                        self.prefs.sidebar_max_days,
                                        self.tr("day(s)", "jour(s)")
                                    )
                                };
                                ui.label(
                                    egui::RichText::new(day_txt)
                                        .font(theme::semibold(12.0))
                                        .color(GOLD),
                                );
                                if ui.small_button("+").clicked() {
                                    self.prefs.sidebar_max_days =
                                        (self.prefs.sidebar_max_days + 1).min(365);
                                    self.save_prefs();
                                }
                            });

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);

                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Visible projects in sidebar",
                                    "Projets visibles dans la barre",
                                ))
                                .font(theme::semibold(11.5))
                                .color(TEXT),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                                for (limit, label) in [
                                    (5usize, "5"),
                                    (12, "12"),
                                    (25, "25"),
                                    (0, "Tous"),
                                ] {
                                    let selected = self.prefs.sidebar_max_projects == limit;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(label)
                                            .size(11.5)
                                            .color(if selected { BASE } else { TEXT_SOFT }),
                                    )
                                    .fill(if selected { GOLD } else { SURFACE_RAISED })
                                    .corner_radius(6.0);
                                    if ui.add(btn).clicked() {
                                        self.prefs.sidebar_max_projects = limit;
                                        self.save_prefs();
                                    }
                                }
                            });

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            let mut show_archived = self.prefs.show_archived;
                            if ui
                                .checkbox(&mut show_archived, self.i18n.t("COMMON$ARCHIVED"))
                                .changed()
                            {
                                action = Some(Action::ShowArchived(show_archived));
                            }
                        });
                }),
            Popup::NewThread(pos) => egui::Area::new(egui::Id::new("new-thread-popup"))
                .fixed_pos(pos)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).fill(SURFACE).show(ui, |ui| {
                        ui.set_width(240.0);
                        if menu_row(ui, &self.i18n.t("HOME$NO_WORKSPACE_OPTION"), false) {
                            action = Some(Action::NewThread(None));
                        }
                        for workspace in self.workspaces.clone() {
                            if menu_row(ui, &workspace.name, false) {
                                action = Some(Action::NewThread(Some(workspace.path.clone())));
                            }
                        }
                        ui.separator();
                        if menu_row(
                            ui,
                            &self.tr("Add project folder...", "Ajouter un dossier de projet..."),
                            false,
                        ) {
                            action = Some(Action::AddProjectFolder);
                        }
                    });
                }),
            Popup::Context { id, pos } => {
                let conversation = self.conversations.iter().find(|c| c.id == id).cloned();
                let Some(conversation) = conversation else {
                    self.popup = None;
                    return;
                };
                let pinned = self.prefs.pinned.iter().any(|p| p == &id);
                let current_ws = conversation.normalized_workspace();
                let proj_pinned = current_ws
                    .as_deref()
                    .map(|w| self.is_project_pinned(w))
                    .unwrap_or(false);
                egui::Area::new(egui::Id::new("context-popup"))
                    .fixed_pos(pos)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                            .corner_radius(8.0)
                            .inner_margin(4.0)
                            .show(ui, |ui| {
                                ui.set_width(196.0);
                                if menu_row(ui, &self.tr("Rename", "Renommer"), false) {
                                    action = Some(Action::Rename(id.clone()));
                                }
                                if menu_row(
                                    ui,
                                    &self.tr(
                                        if proj_pinned {
                                            "Unpin project"
                                        } else {
                                            "Pin project"
                                        },
                                        if proj_pinned {
                                            "Désépingler le projet"
                                        } else {
                                            "Épingler le projet"
                                        },
                                    ),
                                    false,
                                ) {
                                    action = Some(Action::TogglePinProject(current_ws.clone()));
                                }
                                if menu_row(
                                    ui,
                                    &self.tr(
                                        if pinned {
                                            "Remove favorite ★"
                                        } else {
                                            "Favorite ☆"
                                        },
                                        if pinned {
                                            "Retirer des favoris ★"
                                        } else {
                                            "Favori ☆"
                                        },
                                    ),
                                    false,
                                ) {
                                    action = Some(Action::TogglePin(id.clone()));
                                }
                                ui.separator();
                                if menu_row(ui, &self.tr("Delete", "Supprimer"), true) {
                                    action = Some(Action::Delete(
                                        conversation.id.clone(),
                                        conversation.title.clone(),
                                    ));
                                }
                            });
                    })
            }
            Popup::Inspector(pos) => {
                let tks = self.tokens_per_sec_label();
                let total_tk = self.usage.total_tokens;
                let bg_tasks = self.engines.len();
                let current_tab = self.right_panel_tab;
                let context_open = self.context_open;
                egui::Area::new(egui::Id::new("inspector-popup"))
                    .fixed_pos(pos)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                            .corner_radius(10.0)
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                ui.set_width(240.0);

                                // 1. Overview Row (highlighted pill like Image 2 + live tk/s & total tk)
                                let (ov_rect, ov_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 34.0),
                                    egui::Sense::click(),
                                );
                                let ov_resp = ov_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let ov_active = context_open && current_tab == RightPanelTab::Overview;
                                if ov_resp.hovered() || ov_active {
                                    ui.painter().rect_filled(ov_rect, 6.0, SURFACE_RAISED);
                                }
                                ui.painter().text(
                                    egui::pos2(ov_rect.left() + 12.0, ov_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Overview",
                                    theme::semibold(13.0),
                                    TEXT,
                                );
                                ui.painter().text(
                                    egui::pos2(ov_rect.right() - 10.0, ov_rect.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    format!("{} · {} tk", tks, format_number(total_tk)),
                                    egui::FontId::monospace(10.5),
                                    GOLD,
                                );
                                if ov_resp.clicked() {
                                    action = Some(Action::OpenPanelTab(RightPanelTab::Overview));
                                }

                                ui.add_space(4.0);
                                ui.separator();
                                ui.add_space(4.0);

                                // 2. Review Row
                                let (rev_rect, rev_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                let rev_resp = rev_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if rev_resp.hovered() || (context_open && current_tab == RightPanelTab::Review) {
                                    ui.painter().rect_filled(rev_rect, 6.0, SURFACE_RAISED);
                                }
                                theme::diff_icon(
                                    ui.painter(),
                                    egui::pos2(rev_rect.left() + 16.0, rev_rect.center().y),
                                    15.0,
                                    if rev_resp.hovered() { TEXT } else { MUTED },
                                );
                                ui.painter().text(
                                    egui::pos2(rev_rect.left() + 34.0, rev_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Review",
                                    egui::FontId::proportional(13.0),
                                    if rev_resp.hovered() { TEXT } else { TEXT_SOFT },
                                );
                                if rev_resp.clicked() {
                                    action = Some(Action::OpenPanelTab(RightPanelTab::Review));
                                }

                                // 3. Files Row
                                let (files_rect, files_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                let files_resp = files_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if files_resp.hovered() || (context_open && current_tab == RightPanelTab::Files) {
                                    ui.painter().rect_filled(files_rect, 6.0, SURFACE_RAISED);
                                }
                                theme::doc_icon(
                                    ui.painter(),
                                    egui::pos2(files_rect.left() + 16.0, files_rect.center().y),
                                    15.0,
                                    if files_resp.hovered() { TEXT } else { MUTED },
                                );
                                ui.painter().text(
                                    egui::pos2(files_rect.left() + 34.0, files_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Files",
                                    egui::FontId::proportional(13.0),
                                    if files_resp.hovered() { TEXT } else { TEXT_SOFT },
                                );
                                if files_resp.clicked() {
                                    action = Some(Action::OpenPanelTab(RightPanelTab::Files));
                                }

                                // 4. Terminal Row
                                let (term_rect, term_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                let term_resp = term_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if term_resp.hovered() || (context_open && current_tab == RightPanelTab::Terminal) {
                                    ui.painter().rect_filled(term_rect, 6.0, SURFACE_RAISED);
                                }
                                theme::terminal_icon(
                                    ui.painter(),
                                    egui::pos2(term_rect.left() + 16.0, term_rect.center().y),
                                    15.0,
                                    if term_resp.hovered() { TEXT } else { MUTED },
                                );
                                ui.painter().text(
                                    egui::pos2(term_rect.left() + 34.0, term_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Terminal",
                                    egui::FontId::proportional(13.0),
                                    if term_resp.hovered() { TEXT } else { TEXT_SOFT },
                                );
                                if term_resp.clicked() {
                                    action = Some(Action::OpenPanelTab(RightPanelTab::Terminal));
                                }

                                // 5. Extensions Row (with > chevron)
                                let (ext_rect, ext_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                let ext_resp = ext_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if ext_resp.hovered() {
                                    ui.painter().rect_filled(ext_rect, 6.0, SURFACE_RAISED);
                                }
                                theme::toolbox_icon(
                                    ui.painter(),
                                    egui::pos2(ext_rect.left() + 16.0, ext_rect.center().y),
                                    15.0,
                                    if ext_resp.hovered() { TEXT } else { MUTED },
                                );
                                ui.painter().text(
                                    egui::pos2(ext_rect.left() + 34.0, ext_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Extensions",
                                    egui::FontId::proportional(13.0),
                                    if ext_resp.hovered() { TEXT } else { TEXT_SOFT },
                                );
                                theme::chevron(
                                    ui.painter(),
                                    egui::pos2(ext_rect.right() - 12.0, ext_rect.center().y),
                                    8.0,
                                    MUTED,
                                    theme::Chevron::Right,
                                );
                                if ext_resp.clicked() {
                                    action = Some(Action::OpenCustomize);
                                }

                                // 6. Background Tasks Row (with count badge)
                                let (bg_rect, bg_resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                let bg_resp = bg_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if bg_resp.hovered() {
                                    ui.painter().rect_filled(bg_rect, 6.0, SURFACE_RAISED);
                                }
                                theme::layers_icon(
                                    ui.painter(),
                                    egui::pos2(bg_rect.left() + 16.0, bg_rect.center().y),
                                    15.0,
                                    if bg_resp.hovered() { TEXT } else { MUTED },
                                );
                                ui.painter().text(
                                    egui::pos2(bg_rect.left() + 34.0, bg_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Background Tasks",
                                    egui::FontId::proportional(13.0),
                                    if bg_resp.hovered() { TEXT } else { TEXT_SOFT },
                                );
                                let badge_rect = egui::Rect::from_center_size(
                                    egui::pos2(bg_rect.right() - 16.0, bg_rect.center().y),
                                    egui::vec2(20.0, 18.0),
                                );
                                ui.painter().rect_filled(badge_rect, 4.0, SURFACE_RAISED);
                                ui.painter().text(
                                    badge_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    bg_tasks.to_string(),
                                    egui::FontId::proportional(11.0),
                                    if bg_tasks > 0 { GOLD } else { MUTED },
                                );
                                if bg_resp.clicked() {
                                    action = Some(Action::OpenAutomations);
                                }
                            });
                    })
            }
        };
        self.popup_rect = Some(area.response.rect);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if !self.popup_just_opened && ctx.input(|i| i.pointer.any_click()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area.response.rect.contains(pos) {
                    close = true;
                }
            }
        }
        if let Some(action) = action {
            match action {
                Action::Grouped(value) => {
                    self.prefs.grouped = value;
                    self.save_prefs();
                }
                Action::ShowArchived(value) => {
                    self.prefs.show_archived = value;
                    self.save_prefs();
                }
                Action::NewThread(path) => self.create_conversation(None, path),
                Action::AddProjectFolder => {
                    self.open_folder_picker(ctx, FolderPickTarget::Workspace);
                }
                Action::Rename(id) => {
                    let current = self
                        .conversations
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    self.rename_text = current.clone();
                    self.rename = Some((id, current));
                    self.rename_focus_req = true;
                }
                Action::TogglePin(id) => self.toggle_pin(id),
                Action::TogglePinProject(ws) => self.toggle_pin_project(ws),
                Action::Delete(id, title) => {
                    self.confirm = Some(ConfirmKind::Delete { id, title });
                }
                Action::OpenPanelTab(tab) => {
                    self.set_right_panel_open(true, true);
                    self.right_panel_tab = tab;
                    if tab == RightPanelTab::Review {
                        self.refresh_git();
                    }
                }
                Action::OpenCustomize => {
                    self.navigate_to(Screen::Customize);
                }
                Action::OpenAutomations => {
                    self.refresh_automations();
                    self.navigate_to(Screen::Automations);
                }
            }
            close = true;
        }
        if close {
            self.popup = None;
            self.popup_rect = None;
        }
    }

    pub(super) fn draw_command_menu(&mut self, ctx: &egui::Context) {
        if !self.command_menu_open {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        if draw_modal_backdrop(ctx, "command-menu-backdrop") {
            open = false;
        }
        let mut action: Option<CommandAction> = None;
        egui::Window::new(self.t("COMMAND_MENU$ARIA_LABEL"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .fixed_size([620.0, 420.0])
            .anchor(egui::Align2::CENTER_TOP, [0.0, 90.0])
            .open(&mut open)
            .frame(
                egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                let input_id = egui::Id::new("command-input");
                let placeholder = self.t("COMMAND_MENU$PLACEHOLDER");
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 34.0).max(160.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.command_query)
                            .id(input_id)
                            .frame(egui::Frame::NONE)
                            .hint_text(egui::RichText::new(placeholder).color(DIM))
                            .desired_width(input_w)
                            .font(egui::FontId::proportional(16.0)),
                    );
                    if self.command_focus {
                        response.request_focus();
                        self.command_focus = false;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (x_rect, x_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        let x_resp = x_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(self.i18n.t("BUTTON$CLOSE"));
                        if x_resp.hovered() {
                            ui.painter().rect_filled(x_rect, 6.0, SURFACE_RAISED);
                        }
                        theme::x(
                            ui.painter(),
                            x_rect.center(),
                            8.5,
                            if x_resp.hovered() { TEXT } else { MUTED },
                        );
                        if x_resp.clicked() {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(8.0);
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.cursor().top(),
                    egui::Stroke::new(1.0, BORDER),
                );
                ui.add_space(6.0);
                let query = self.command_query.trim().to_lowercase();
                let mut any = false;
                egui::ScrollArea::vertical()
                    .max_height(330.0)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(self.t("COMMAND_MENU$GROUP_NAVIGATION"))
                                .size(10.0)
                                .color(DIM),
                        );
                        let nav = [
                            (
                                self.tr("New Conversation", "Nouvelle conversation"),
                                CommandAction::NewChat,
                            ),
                            (
                                self.tr("Conversation History", "Historique des conversations"),
                                CommandAction::History,
                            ),
                            (
                                self.tr("Automations", "Automatisations"),
                                CommandAction::Automate,
                            ),
                            (
                                self.tr("Customizations", "Personnalisations"),
                                CommandAction::Customize,
                            ),
                            (self.t("SIDEBAR$SETTINGS"), CommandAction::Settings),
                            (
                                self.tr("Toggle sidebar", "Afficher/masquer la barre latérale"),
                                CommandAction::ToggleSidebar,
                            ),
                        ];
                        for (label, cmd) in nav {
                            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                                continue;
                            }
                            any = true;
                            if palette_row(ui, &label) {
                                action = Some(cmd);
                            }
                        }
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(self.t("SIDEBAR$CONVERSATIONS"))
                                .size(10.0)
                                .color(DIM),
                        );
                        let mut matches = 0;
                        for conversation in self.conversations.iter() {
                            if matches >= 10 {
                                break;
                            }
                            if !query.is_empty()
                                && !conversation.title.to_lowercase().contains(&query)
                            {
                                continue;
                            }
                            matches += 1;
                            any = true;
                            let suffix = conversation
                                .normalized_workspace()
                                .map(|w| crate::model::workspace_label(&w))
                                .unwrap_or_else(|| relative_time(&conversation.updated_at));
                            if palette_row_with_detail(ui, &conversation.title, &suffix) {
                                action = Some(CommandAction::Conversation(conversation.id.clone()));
                            }
                        }
                        if !any {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new(self.t("COMMAND_MENU$NO_RESULTS_TITLE"))
                                    .size(13.0)
                                    .color(TEXT_SOFT),
                            );
                            ui.label(
                                egui::RichText::new(self.t("COMMAND_MENU$NO_RESULTS_DESCRIPTION"))
                                    .size(11.0)
                                    .color(MUTED),
                            );
                        }
                    });
            });
        if !open || close_clicked {
            self.command_menu_open = false;
        }
        if let Some(action) = action {
            self.command_menu_open = false;
            match action {
                CommandAction::NewChat => {
                    self.navigate_to(Screen::Home);
                    self.popup = None;
                }
                CommandAction::History => self.navigate_to(Screen::History),
                CommandAction::Conversation(id) => self.show_conversation(id),
                CommandAction::Settings => self.open_settings(),
                CommandAction::Customize => self.navigate_to(Screen::Customize),
                CommandAction::Automate => {
                    self.refresh_automations();
                    self.navigate_to(Screen::Automations);
                }
                CommandAction::ToggleSidebar => {
                    self.prefs.collapsed = !self.prefs.collapsed;
                    self.save_prefs();
                }
            }
        }
    }
    pub(super) fn draw_dialogs(&mut self, ctx: &egui::Context) {
        if self.workspace_dialog {
            if self.workspace_pick.is_none() {
                self.workspace_pick = self.selected_workspace.as_ref().map(|w| w.path.clone());
            }
            let mut open = true;
            if draw_modal_backdrop(ctx, "workspace-modal-backdrop") {
                if self.workspace_menu_open {
                    self.workspace_menu_open = false;
                } else {
                    open = false;
                }
            }
            egui::Window::new(self.tr("Open workspace", "Ouvrir l'espace de travail"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(egui::Frame::NONE.fill(SURFACE).corner_radius(14.0).inner_margin(20.0))
                .show(ctx, |ui| {
                    ui.set_width(392.0);
                    if Self::dialog_header(ui, &self.tr("Open workspace", "Ouvrir l'espace de travail")) {
                        open = false;
                    }
                    ui.add_space(14.0);

                    let (field, field_resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 40.0),
                        egui::Sense::click(),
                    );
                    let hovered = field_resp.hovered();
                    ui.painter().rect_filled(
                        field,
                        8.0,
                        if hovered { BORDER } else { SURFACE_RAISED },
                    );
                    ui.painter().rect_stroke(
                        field,
                        8.0,
                        egui::Stroke::new(1.0, if self.workspace_menu_open { BORDER_STRONG } else { BORDER }),
                        egui::StrokeKind::Inside,
                    );
                    let icon_rect = egui::Rect::from_center_size(
                        egui::pos2(field.left() + 18.0, field.center().y),
                        egui::vec2(14.0, 12.0),
                    );
                    ui.painter().rect_stroke(
                        icon_rect,
                        2.0,
                        egui::Stroke::new(1.2, MUTED),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().hline(
                        icon_rect.x_range().shrink(2.0),
                        icon_rect.center().y,
                        egui::Stroke::new(1.0, MUTED),
                    );
                    let label = self
                        .workspace_pick
                        .clone()
                        .unwrap_or_else(|| self.tr("Select a workspace", "Selectionner un espace de travail"));
                    ui.painter().text(
                        egui::pos2(field.left() + 34.0, field.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.5),
                        if self.workspace_pick.is_some() { TEXT } else { TEXT_SOFT },
                    );
                    theme::chevron(
                        ui.painter(),
                        egui::pos2(field.right() - 16.0, field.center().y),
                        9.0,
                        MUTED,
                        theme::Chevron::Down,
                    );
                    let mut just_toggled_menu = false;
                    if field_resp.clicked() {
                        self.workspace_menu_open = !self.workspace_menu_open;
                        just_toggled_menu = true;
                    }

                    let missing = self
                        .prefs
                        .workspace_paths
                        .iter()
                        .filter(|path| !std::path::Path::new(path).is_dir())
                        .count();
                    if missing > 0 || self.prefs.workspace_paths.is_empty() {
                        ui.add_space(10.0);
                        egui::Frame::NONE
                            .fill(SURFACE_RAISED)
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Some workspace folders could not be loaded.",
                                        "Certains dossiers d'espace de travail n'ont pas pu etre charges.",
                                    ))
                                    .size(12.0)
                                    .color(TEXT_SOFT),
                                );
                            });
                    }

                    ui.add_space(12.0);
                    let (confirm, confirm_resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 40.0),
                        egui::Sense::click(),
                    );
                    let confirm_resp = confirm_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        confirm,
                        8.0,
                        if confirm_resp.hovered() { BORDER } else { SURFACE_RAISED },
                    );
                    ui.painter().text(
                        confirm.center(),
                        egui::Align2::CENTER_CENTER,
                        self.tr("Confirm", "Confirmer"),
                        egui::FontId::proportional(13.5),
                        TEXT,
                    );
                    if confirm_resp.clicked() {
                        self.selected_workspace = self.workspace_pick.clone().map(|path| {
                            let name = std::path::Path::new(&path)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.clone());
                            Workspace {
                                id: path.clone(),
                                name,
                                path,
                                parent_path: None,
                            }
                        });
                        self.workspace_dialog = false;
                        self.workspace_menu_open = false;
                    }

                    if self.workspace_menu_open {
                        let mut picked: Option<String> = None;
                        let mut add_folder = false;
                        let menu_area = egui::Area::new(egui::Id::new("workspace-menu"))
                            .fixed_pos(field.left_bottom() + egui::vec2(0.0, 6.0))
                            .order(egui::Order::Tooltip)
                            .show(ctx, |ui| {
                                egui::Frame::popup(ui.style())
                                    .fill(SURFACE)
                                    .stroke(egui::Stroke::new(1.0, BORDER))
                                    .show(ui, |ui| {
                                        ui.set_width(352.0);
                                        if menu_row(
                                            ui,
                                            &self.tr("No workspace", "Aucun espace de travail"),
                                            self.workspace_pick.is_none(),
                                        ) {
                                            picked = Some(String::new());
                                        }
                                        for path in self.prefs.workspace_paths.clone() {
                                            let selected =
                                                self.workspace_pick.as_deref() == Some(path.as_str());
                                            if menu_row(ui, &path, selected) {
                                                picked = Some(path);
                                            }
                                        }
                                        ui.separator();
                                        if menu_row(ui, &self.tr("Add a folder...", "Ajouter un dossier..."), false) {
                                            add_folder = true;
                                        }
                                    });
                            });
                        let menu_rect = menu_area.response.rect;
                        let clicked_outside_menu = !just_toggled_menu
                            && ctx.input(|i| i.pointer.any_pressed())
                            && ctx.input(|i| {
                                i.pointer
                                    .interact_pos()
                                    .is_some_and(|p| !menu_rect.contains(p) && !field.contains(p))
                            });
                        if let Some(path) = picked {
                            self.workspace_pick = if path.is_empty() { None } else { Some(path) };
                            self.workspace_menu_open = false;
                        } else if add_folder {
                            self.open_folder_picker(ctx, FolderPickTarget::Workspace);
                            self.workspace_menu_open = false;
                        } else if clicked_outside_menu {
                            self.workspace_menu_open = false;
                        }
                    }
                });
            if !open {
                self.workspace_dialog = false;
                self.workspace_menu_open = false;
            }
        }
        if self.plugins_dialog {
            let mut open = true;
            if draw_modal_backdrop(ctx, "plugins-modal-backdrop") {
                open = false;
            }
            let cached_plugins = self.cached_installed_plugins();
            let cached_extensions = self.cached_installed_extensions();
            egui::Window::new(self.tr("Add plugins", "Ajouter des plugins"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(egui::Frame::NONE.fill(SURFACE).corner_radius(12.0).inner_margin(16.0).stroke(egui::Stroke::new(1.0, BORDER)))
                .show(ctx, |ui| {
                    ui.set_width(520.0);
                    if Self::dialog_header(ui, &self.tr("Add plugins", "Ajouter des plugins")) {
                        open = false;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "Select the plugins to load when this conversation starts.",
                            "Selectionnez les plugins a charger au demarrage de cette conversation.",
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                    let hint = self.tr(
                        "Search plugins by name, description or source",
                        "Rechercher des plugins par nom, description ou source",
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.plugin_query)
                            .desired_width(f32::INFINITY)
                            .hint_text(hint),
                    );
                    ui.add_space(10.0);
                    let query = self.plugin_query.to_lowercase();
                    let mut all_plugins = vec!["github".to_string()];
                    for p in &cached_plugins {
                        if !all_plugins.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                            all_plugins.push(p.clone());
                        }
                    }
                    for e in &cached_extensions {
                        if !all_plugins.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                            all_plugins.push(e.clone());
                        }
                    }
                    let items: Vec<String> = all_plugins
                        .into_iter()
                        .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
                        .collect();
                    let mut gh_toggle: Option<bool> = None;
                    let mut plugin_changes: Vec<(String, bool)> = Vec::new();
                    if items.is_empty() {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(self.tr("No plugins available.", "Aucun plugin disponible."))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(30.0);
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("plugins-dialog-scroll")
                            .max_height(340.0)
                            .show(ui, |ui| {
                                for name in items {
                                    if name == "github" {
                                        let mut checked = self.github.enabled;
                                        if ui.checkbox(&mut checked, "github (GitHub API & Repo Tools)").changed() {
                                            gh_toggle = Some(checked);
                                        }
                                    } else {
                                        let mut checked = !self
                                            .prefs
                                            .disabled_plugins
                                            .iter()
                                            .any(|p| p.eq_ignore_ascii_case(&name));
                                        if ui.checkbox(&mut checked, &name).changed() {
                                            plugin_changes.push((name.clone(), checked));
                                        }
                                    }
                                }
                            });
                    }
                    if let Some(on) = gh_toggle {
                        self.github.enabled = on;
                        let _ = crate::github::save_settings(&self.github);
                    }
                    for (name, enabled) in plugin_changes {
                        if enabled {
                            self.prefs
                                .disabled_plugins
                                .retain(|p| !p.eq_ignore_ascii_case(&name));
                            if !self.plugin_selection.contains(&name) {
                                self.plugin_selection.push(name);
                            }
                        } else {
                            if !self
                                .prefs
                                .disabled_plugins
                                .iter()
                                .any(|p| p.eq_ignore_ascii_case(&name))
                            {
                                self.prefs.disabled_plugins.push(name.clone());
                            }
                            self.plugin_selection.retain(|n| n != &name);
                        }
                        self.save_prefs();
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                self.plugin_selection.len(),
                                self.tr("selected", "selectionne(s)")
                            ))
                            .size(12.0)
                            .color(MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Self::gold_button(ui, &self.tr("Done", "Termine")) {
                                self.plugins_dialog = false;
                            }
                        });
                    });
                });
            if !open {
                self.plugins_dialog = false;
            }
        }

        if self.tools_dialog {
            let mut open = true;
            if draw_modal_backdrop(ctx, "tools-modal-backdrop") {
                open = false;
            }
            egui::Window::new(self.tr("Configure tools", "Configurer les outils"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(egui::Frame::NONE.fill(SURFACE).corner_radius(12.0).inner_margin(16.0).stroke(egui::Stroke::new(1.0, BORDER)))
                .show(ctx, |ui| {
                    ui.set_width(540.0);
                    if Self::dialog_header(ui, &self.tr("Configure tools", "Configurer les outils")) {
                        open = false;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "Choose the tools this agent can use when the conversation starts.",
                            "Choisissez les outils que cet agent peut utiliser au demarrage de la conversation.",
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                    let all_defs = crate::tools::definitions();
                    let all_names: Vec<String> = all_defs
                        .iter()
                        .filter_map(|t| t["function"]["name"].as_str().map(str::to_string))
                        .filter(|n| n != "finish")
                        .collect();
                    let is_readonly_tool = |n: &str| {
                        let l = n.to_ascii_lowercase();
                        l.contains("read")
                            || l.contains("list")
                            || l.contains("search")
                            || l.contains("grep")
                            || l.contains("glob")
                            || l.contains("find")
                            || l.contains("web")
                            || l.contains("fetch")
                            || l.contains("status")
                            || l.contains("diff")
                            || l.contains("log")
                    };
                    let is_minimal_tool = |n: &str| {
                        matches!(
                            n,
                            "read_file"
                                | "list_directory"
                                | "search_files"
                                | "grep"
                                | "glob"
                                | "find_files"
                        )
                    };
                    let preset_label = if self.prefs.disabled_tools.is_empty() {
                        self.tr("All tools", "Tous les outils")
                    } else if all_names
                        .iter()
                        .all(|n| self.prefs.disabled_tools.contains(n) != is_readonly_tool(n))
                    {
                        self.tr("Read-only", "Lecture seule")
                    } else if all_names
                        .iter()
                        .all(|n| self.prefs.disabled_tools.contains(n) != is_minimal_tool(n))
                    {
                        self.tr("Minimal", "Minimal")
                    } else {
                        self.tr("Custom", "Personnalisé")
                    };
                    let mut apply_preset: Option<u8> = None;
                    egui::ComboBox::from_id_salt("tools-preset")
                        .width(ui.available_width())
                        .selected_text(&preset_label)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.prefs.disabled_tools.is_empty(),
                                    self.tr("All tools", "Tous les outils"),
                                )
                                .clicked()
                            {
                                apply_preset = Some(0);
                            }
                            if ui
                                .selectable_label(
                                    preset_label == self.tr("Read-only", "Lecture seule"),
                                    self.tr("Read-only", "Lecture seule"),
                                )
                                .clicked()
                            {
                                apply_preset = Some(1);
                            }
                            if ui
                                .selectable_label(
                                    preset_label == self.tr("Minimal", "Minimal"),
                                    self.tr("Minimal", "Minimal"),
                                )
                                .clicked()
                            {
                                apply_preset = Some(2);
                            }
                        });
                    if let Some(preset) = apply_preset {
                        self.prefs.disabled_tools = match preset {
                            0 => Vec::new(),
                            1 => all_names
                                .iter()
                                .filter(|n| !is_readonly_tool(n))
                                .cloned()
                                .collect(),
                            _ => all_names
                                .iter()
                                .filter(|n| !is_minimal_tool(n))
                                .cloned()
                                .collect(),
                        };
                        self.save_prefs();
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "The agent receives the enabled tools. Switch one off to hide it from the model.",
                            "L'agent recoit les outils actives. Desactivez-en un pour le retirer du modele.",
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                    let mut changes: Vec<(String, bool)> = Vec::new();
                    egui::ScrollArea::vertical()
                        .id_salt("tools-dialog-scroll")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            for tool in &all_defs {
                                let name = tool["function"]["name"].as_str().unwrap_or("").to_string();
                                if name == "finish" {
                                    continue;
                                }
                                let description = tool["function"]["description"].as_str().unwrap_or("");
                                let mut enabled = !self.prefs.disabled_tools.contains(&name);
                                ui.horizontal(|ui| {
                                    ui.add_space(2.0);
                                    if Self::toggle_switch(ui, &mut enabled) {
                                        changes.push((name.clone(), enabled));
                                    }
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(egui::RichText::new(&name).size(12.5).monospace().color(TEXT));
                                        ui.label(egui::RichText::new(description).size(11.5).color(MUTED));
                                    });
                                });
                                ui.add_space(10.0);
                            }
                        });
                    for (name, enabled) in changes {
                        if enabled {
                            self.prefs.disabled_tools.retain(|n| n != &name);
                        } else if !self.prefs.disabled_tools.contains(&name) {
                            self.prefs.disabled_tools.push(name);
                        }
                        self.save_prefs();
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let enabled_count = all_names
                            .iter()
                            .filter(|n| !self.prefs.disabled_tools.contains(n))
                            .count();
                        ui.label(
                            egui::RichText::new(format!("{enabled_count} / {}", all_names.len()))
                                .size(12.0)
                                .color(MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Self::gold_button(ui, &self.tr("Done", "Termine")) {
                                self.tools_dialog = false;
                            }
                        });
                    });
                });
            if !open {
                self.tools_dialog = false;
            }
        }
        if self.speech_help_open {
            let mut open = true;
            if draw_modal_backdrop(ctx, "speech-help-backdrop") {
                open = false;
            }
            egui::Window::new(self.tr("Voice input", "Saisie vocale"))
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "Windows blocked speech recognition because its privacy policy was not accepted.",
                            "Windows a bloque la reconnaissance vocale car sa politique de confidentialite n'a pas ete acceptee.",
                        ))
                        .size(12.5)
                        .color(TEXT_SOFT),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "Open Settings > Privacy and security > Speech, enable online speech recognition, then try again.",
                            "Ouvrez Parametres > Confidentialite et securite > Parole, activez la reconnaissance vocale en ligne, puis reessayez.",
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr("Open Windows settings", "Ouvrir les parametres Windows")).clicked() {
                            let _ = std::process::Command::new("cmd")
                                .args(["/C", "start", "ms-settings:privacy-speech"])
                                .spawn();
                        }
                        if ui.button(self.i18n.t("BUTTON$CLOSE")).clicked() {
                            self.speech_help_open = false;
                        }
                    });
                });
            if !open {
                self.speech_help_open = false;
            }
        }

        if self.about_open {
            let mut open = true;
            if draw_modal_backdrop(ctx, "about-modal-backdrop") {
                open = false;
            }
            egui::Window::new(self.tr("About", "A propos"))
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(egui::RichText::new("MashFlow").size(16.0).color(TEXT));
                    ui.label(
                        egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .size(12.0)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {} ({})",
                            self.tr("Provider:", "Fournisseur :"),
                            self.llm.info().label,
                            self.llm.model()
                        ))
                        .size(12.0)
                        .color(TEXT_SOFT),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {}",
                            self.tr("Conversations:", "Conversations :"),
                            self.conversations.len()
                        ))
                        .size(12.0)
                        .color(TEXT_SOFT),
                    );
                    let dir = store::data_dir();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} {}",
                            self.tr("Data folder:", "Dossier de donnees :"),
                            dir.display()
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr("Open data folder", "Ouvrir le dossier")).clicked() {
                            let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                        }
                        if ui.button(self.i18n.t("BUTTON$CLOSE")).clicked() {
                            self.about_open = false;
                        }
                    });
                });
            if !open {
                self.about_open = false;
            }
        }
        if let Some((id, _)) = self.rename.clone() {
            let mut close = false;
            if draw_modal_backdrop(ctx, "rename-modal-backdrop") {
                close = true;
            }
            egui::Window::new(" mashflow-rename-dialog ")
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(14.0)
                        .inner_margin(22.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    if Self::dialog_header(ui, &self.i18n.t("BUTTON$RENAME")) {
                        close = true;
                    }
                    ui.add_space(12.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.rename_text)
                            .id(egui::Id::new("rename-dialog-input"))
                            .desired_width(f32::INFINITY)
                            .margin(egui::vec2(10.0, 9.0)),
                    );
                    if self.rename_focus_req {
                        response.request_focus();
                        self.rename_focus_req = false;
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let title = self.rename_text.trim().to_string();
                        self.rename(id.clone(), title);
                        close = true;
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if Self::gold_button(ui, &self.i18n.t("BUTTON$SAVE")) {
                            let title = self.rename_text.trim().to_string();
                            self.rename(id.clone(), title);
                            close = true;
                        }
                        ui.add_space(6.0);
                        if ui.button(self.i18n.t("BUTTON$CANCEL")).clicked() {
                            close = true;
                        }
                    });
                });
            if close {
                self.rename = None;
                self.rename_focus_req = false;
            }
        }

        if let Some(confirm) = self.confirm.clone() {
            let (title, message, confirm_label, danger) = match &confirm {
                ConfirmKind::Delete { title, .. } => (
                    self.i18n.t("COMMON$DELETE_CONVERSATION"),
                    if title.is_empty() {
                        self.i18n.t("CONVERSATION$DELETE_WARNING")
                    } else {
                        self.i18n.args(
                            "CONVERSATION$DELETE_WARNING_WITH_TITLE",
                            &[("title", title.clone())],
                        )
                    },
                    self.i18n.t("ACTION$CONFIRM_DELETE"),
                    true,
                ),
                ConfirmKind::Archive { title, .. } => (
                    self.i18n.t("COMMON$ARCHIVE_CONVERSATION"),
                    if title.is_empty() {
                        self.i18n.t("CONVERSATION$ARCHIVE_WARNING")
                    } else {
                        self.i18n.args(
                            "CONVERSATION$ARCHIVE_WARNING_WITH_TITLE",
                            &[("title", title.clone())],
                        )
                    },
                    self.i18n.t("ACTION$CONFIRM_ARCHIVE"),
                    false,
                ),
                ConfirmKind::Stop { .. } => (
                    self.i18n.t("CONVERSATION$CONFIRM_CLOSE_CONVERSATION"),
                    self.i18n.t("CONVERSATION$CLOSE_CONVERSATION_WARNING"),
                    self.i18n.t("ACTION$CONFIRM_CLOSE"),
                    true,
                ),
                ConfirmKind::Rewind { .. } => (
                    self.tr("Return to this message", "Revenir à ce message"),
                    self.tr(
                        "Choose how you want to return to this point in the conversation. Your original message will be placed back into the composer.",
                        "Choisissez comment revenir à ce moment de la conversation. Votre message sera replacé dans la zone de saisie.",
                    ),
                    self.tr("Rewind chat only", "Rembobiner uniquement le chat"),
                    false,
                ),
                ConfirmKind::DeleteAutomation { name, .. } => (
                    self.tr("Delete automation", "Supprimer l'automatisation"),
                    format!(
                        "{} « {} » ?",
                        self.tr(
                            "Are you sure you want to permanently delete the automation",
                            "Voulez-vous vraiment supprimer définitivement l'automatisation",
                        ),
                        name
                    ),
                    self.tr("Delete", "Supprimer"),
                    true,
                ),
                ConfirmKind::RevertFile { file_path, .. } => (
                    self.tr("Revert file changes", "Annuler les modifications du fichier"),
                    format!(
                        "{} « {} » ?",
                        self.tr(
                            "Restore the previous version of",
                            "Rétablir la version précédente de",
                        ),
                        file_path
                    ),
                    self.tr("Revert file", "Rétablir le fichier"),
                    true,
                ),
                ConfirmKind::RemoveGitHubToken { is_org } => (
                    if *is_org {
                        self.tr(
                            "Remove Organization GitHub token",
                            "Supprimer la clé API Organisation GitHub",
                        )
                    } else {
                        self.tr("Remove GitHub tokens", "Supprimer les clés API GitHub")
                    },
                    if *is_org {
                        self.tr(
                            "This will clear your saved GitHub organization token.",
                            "Cela effacera la clé API GitHub de votre organisation.",
                        )
                    } else {
                        self.tr(
                            "This will clear your saved GitHub personal and organization API tokens.",
                            "Cela effacera vos clés API GitHub enregistrées (compte et organisation).",
                        )
                    },
                    self.tr("Remove", "Supprimer"),
                    true,
                ),
                ConfirmKind::RemoveGitHubRepo { full_name, .. } => (
                    self.tr("Remove GitHub repository", "Retirer le dépôt GitHub"),
                    format!(
                        "{} « {} » ? {}",
                        self.tr(
                            "Remove this repository from MashFlow:",
                            "Retirer ce dépôt de MashFlow :",
                        ),
                        full_name,
                        self.tr(
                            "(Local files on disk are kept.)",
                            "(Les fichiers locaux sur disque sont conservés.)",
                        )
                    ),
                    self.tr("Remove", "Retirer"),
                    true,
                ),
            };

            let mut close = false;
            if draw_modal_backdrop(ctx, "confirm-modal-backdrop") {
                close = true;
            }
            egui::Window::new(" mashflow-confirm-dialog ")
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(16.0)
                        .shadow(egui::Shadow {
                            offset: [0, 12],
                            blur: 32,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(150),
                        })
                        .inner_margin(24.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(470.0);
                    if Self::dialog_header(ui, &title) {
                        close = true;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(message)
                            .font(egui::FontId::proportional(12.5))
                            .color(TEXT_SOFT),
                    );
                    ui.add_space(16.0);

                    if let ConfirmKind::Rewind { id, event_id } = confirm.clone() {
                        // Option 1 card: Restore modified files + Rewind chat
                        let (btn1_r, btn1_resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 58.0),
                            egui::Sense::click(),
                        );
                        let btn1_resp = btn1_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let btn1_fill = if btn1_resp.hovered() {
                            egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 36)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 20)
                        };
                        let btn1_stroke = if btn1_resp.hovered() {
                            GOLD
                        } else {
                            egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 130)
                        };
                        ui.painter().rect_filled(btn1_r, 11.0, btn1_fill);
                        ui.painter().rect_stroke(
                            btn1_r,
                            11.0,
                            egui::Stroke::new(1.2, btn1_stroke),
                            egui::StrokeKind::Inside,
                        );
                        let icon1_center = egui::pos2(btn1_r.left() + 24.0, btn1_r.center().y);
                        ui.painter().circle_filled(
                            icon1_center,
                            15.0,
                            egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 45),
                        );
                        theme::rewind(ui.painter(), icon1_center, 14.0, GOLD);
                        ui.painter().text(
                            egui::pos2(btn1_r.left() + 50.0, btn1_r.top() + 20.0),
                            egui::Align2::LEFT_CENTER,
                            self.tr(
                                "Restore modified files + Rewind chat",
                                "Restaurer les fichiers modifiés + Rembobiner",
                            ),
                            theme::semibold(13.0),
                            TEXT,
                        );
                        ui.painter().text(
                            egui::pos2(btn1_r.left() + 50.0, btn1_r.top() + 39.0),
                            egui::Align2::LEFT_CENTER,
                            self.tr(
                                "Reverts workspace files to their checkpoint state before this message",
                                "Rétablit les fichiers du projet tels qu'ils étaient avant ce message",
                            ),
                            egui::FontId::proportional(11.5),
                            TEXT_SOFT,
                        );
                        if btn1_resp.clicked() {
                            self.pause(id.clone());
                            self.stream_text.clear();
                            self.stream_reasoning.clear();
                            match store::rewind_conversation(&id, &event_id, true) {
                                Ok((_, restored_files, user_text)) => {
                                    if let Some(txt) = user_text {
                                        if self.chat_input.trim().is_empty() {
                                            self.chat_input = txt;
                                        }
                                    }
                                    self.show_conversation(id.clone());
                                    self.load_conversation_view(id.clone());
                                    self.refresh_git();
                                    self.toast(
                                        format!(
                                            "Conversation rembobinée ({} fichier(s) restauré(s)).",
                                            restored_files
                                        ),
                                        false,
                                    );
                                }
                                Err(err) => self.toast(err, true),
                            }
                            close = true;
                        }

                        ui.add_space(10.0);

                        // Option 2 card: Rewind chat only
                        let (btn2_r, btn2_resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 58.0),
                            egui::Sense::click(),
                        );
                        let btn2_resp = btn2_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            btn2_r,
                            11.0,
                            if btn2_resp.hovered() {
                                SURFACE_RAISED
                            } else {
                                BASE
                            },
                        );
                        ui.painter().rect_stroke(
                            btn2_r,
                            11.0,
                            egui::Stroke::new(
                                1.0,
                                if btn2_resp.hovered() {
                                    GOLD
                                } else {
                                    BORDER_STRONG
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let icon2_center = egui::pos2(btn2_r.left() + 24.0, btn2_r.center().y);
                        ui.painter()
                            .circle_filled(icon2_center, 15.0, SURFACE_RAISED);
                        theme::rewind(
                            ui.painter(),
                            icon2_center,
                            13.5,
                            if btn2_resp.hovered() { GOLD } else { TEXT_SOFT },
                        );
                        ui.painter().text(
                            egui::pos2(btn2_r.left() + 50.0, btn2_r.top() + 20.0),
                            egui::Align2::LEFT_CENTER,
                            &confirm_label,
                            theme::semibold(13.0),
                            TEXT,
                        );
                        ui.painter().text(
                            egui::pos2(btn2_r.left() + 50.0, btn2_r.top() + 39.0),
                            egui::Align2::LEFT_CENTER,
                            self.tr(
                                "Keeps your current files untouched and only rewinds the chat",
                                "Conserve vos fichiers actuels intacts et rembobine uniquement les messages",
                            ),
                            egui::FontId::proportional(11.5),
                            TEXT_SOFT,
                        );
                        if btn2_resp.clicked() {
                            self.pause(id.clone());
                            self.stream_text.clear();
                            self.stream_reasoning.clear();
                            match store::rewind_conversation(&id, &event_id, false) {
                                Ok((_, _, user_text)) => {
                                    if let Some(txt) = user_text {
                                        if self.chat_input.trim().is_empty() {
                                            self.chat_input = txt;
                                        }
                                    }
                                    self.show_conversation(id.clone());
                                    self.load_conversation_view(id.clone());
                                    self.toast(
                                        self.tr(
                                            "Rewound to this message.",
                                            "Retour à ce message effectué.",
                                        ),
                                        false,
                                    );
                                }
                                Err(error) => self.toast(error, true),
                            }
                            close = true;
                        }

                        ui.add_space(16.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let cancel_lbl = self.i18n.t("BUTTON$CANCEL");
                            let (cancel_r, cancel_resp) = ui.allocate_exact_size(
                                egui::vec2(104.0, 34.0),
                                egui::Sense::click(),
                            );
                            let cancel_resp =
                                cancel_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                cancel_r,
                                8.0,
                                if cancel_resp.hovered() {
                                    SURFACE_RAISED
                                } else {
                                    BASE
                                },
                            );
                            ui.painter().rect_stroke(
                                cancel_r,
                                8.0,
                                egui::Stroke::new(
                                    1.0,
                                    if cancel_resp.hovered() {
                                        BORDER_STRONG
                                    } else {
                                        BORDER
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                cancel_r.center(),
                                egui::Align2::CENTER_CENTER,
                                &cancel_lbl,
                                theme::semibold(12.0),
                                if cancel_resp.hovered() {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            if cancel_resp.clicked() {
                                close = true;
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            let fill_col = if danger { RED } else { GOLD };
                            let button = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(confirm_label)
                                        .font(theme::semibold(12.0))
                                        .color(BASE),
                                )
                                .fill(fill_col)
                                .corner_radius(7.0)
                                .min_size(egui::vec2(110.0, 32.0)),
                            );
                            if button.clicked() {
                                match confirm.clone() {
                                    ConfirmKind::Delete { id, .. } => self.delete(id),
                                    ConfirmKind::Archive { id, .. } => self.archive(id),
                                    ConfirmKind::Stop { id } => self.pause(id),
                                    ConfirmKind::Rewind { .. } => {}
                                    ConfirmKind::DeleteAutomation { id, name } => {
                                        let _ = store::delete_automation(&id);
                                        self.refresh_automations();
                                        self.toast(
                                            format!(
                                                "{} « {} ».",
                                                self.tr(
                                                    "Deleted automation",
                                                    "Automatisation supprimée :"
                                                ),
                                                name
                                            ),
                                            false,
                                        );
                                    }
                                    ConfirmKind::RevertFile {
                                        conv_id,
                                        workspace,
                                        file_path,
                                        action_id,
                                    } => {
                                        self.spawn_revert_single_file(
                                            conv_id, workspace, file_path, action_id,
                                        );
                                    }
                                    ConfirmKind::RemoveGitHubToken { is_org } => {
                                        if is_org {
                                            self.github.org_token.clear();
                                            self.github_org_token_input.clear();
                                        } else {
                                            self.github.token.clear();
                                            self.github.org_token.clear();
                                            self.github.login.clear();
                                            self.github_token_input.clear();
                                            self.github_org_token_input.clear();
                                            self.github_remotes.clear();
                                            self.github_repos_fetched_once = false;
                                        }
                                        let _ = crate::github::save_settings(&self.github);
                                        self.toast(
                                            self.tr(
                                                "GitHub token removed.",
                                                "Clé API GitHub supprimée.",
                                            ),
                                            false,
                                        );
                                    }
                                    ConfirmKind::RemoveGitHubRepo { id, full_name } => {
                                        self.github.repos.retain(|r| r.id != id);
                                        let _ = crate::github::save_settings(&self.github);
                                        self.toast(
                                            format!(
                                                "{} « {} ».",
                                                self.tr("Removed repository", "Dépôt retiré :"),
                                                full_name
                                            ),
                                            false,
                                        );
                                    }
                                }
                                close = true;
                            }
                            ui.add_space(6.0);
                            if ui.button(self.i18n.t("BUTTON$CANCEL")).clicked() {
                                close = true;
                            }
                        });
                    }
                });
            if close {
                self.confirm = None;
            }
        }
    }

    /// In-app fallback for "Add folder for the agent": type or paste an absolute path.
    ///
    /// Windows sessions where the native picker is unavailable (locked COM, dialog owned by
    /// another process) used to make the menu item a dead end. The path is validated before
    /// being granted, so a typo produces a clear message instead of a silent failure.
    pub(super) fn draw_folder_path_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.folder_path_dialog.clone() else {
            return;
        };
        let mut open = true;
        if draw_modal_backdrop(ctx, "folder-path-backdrop") {
            open = false;
        }
        let mut submit = false;
        let mut browse = false;
        egui::Window::new(self.tr("Add a folder for the agent", "Ajouter un dossier pour l'agent"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::NONE.fill(SURFACE).corner_radius(14.0).inner_margin(20.0))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                if Self::dialog_header(
                    ui,
                    &self.tr("Add a folder for the agent", "Ajouter un dossier pour l'agent"),
                ) {
                    open = false;
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "Absolute path of the folder to share (read/write) with the agent:",
                        "Chemin absolu du dossier à partager (lecture/écriture) avec l'agent :",
                    ))
                    .size(11.5)
                    .color(TEXT_SOFT),
                );
                ui.add_space(8.0);
                let field = egui::TextEdit::singleline(&mut text)
                    .hint_text(self.tr("C:\\Projects\\my-app", "C:\\Projets\\mon-app"))
                    .desired_width(f32::INFINITY)
                    .font(egui::FontId::monospace(12.5))
                    .margin(egui::vec2(10.0, 9.0));
                let resp = ui.add(field);
                if resp.gained_focus() || self.popup_just_opened {
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                ui.add_space(6.0);
                let trimmed = text.trim().to_string();
                let valid = !trimmed.is_empty() && std::path::Path::new(&trimmed).is_dir();
                if !trimmed.is_empty() && !valid {
                    ui.label(
                        egui::RichText::new(self.tr(
                            "This folder does not exist.",
                            "Ce dossier n'existe pas.",
                        ))
                        .size(11.0)
                        .color(RED),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(self.tr("Browse…", "Parcourir…"))
                        .on_hover_text(self.tr(
                            "Open the system folder picker",
                            "Ouvrir le sélecteur de dossier du système",
                        ))
                        .clicked()
                    {
                        browse = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(valid, egui::Button::new(self.tr("Add", "Ajouter")))
                            .clicked()
                        {
                            submit = true;
                        }
                        if ui.button(self.tr("Cancel", "Annuler")).clicked() {
                            open = false;
                        }
                    });
                });
            });
        self.folder_path_dialog = if open { Some(text.clone()) } else { None };
        if browse {
            // Same non-blocking picker as the "+" menu: a synchronous dialog here froze the
            // frame for as long as the Explorer window stayed open.
            self.open_folder_picker(ctx, FolderPickTarget::AgentShare);
            return;
        }
        if submit && open {
            let path = text.trim().to_string();
            if std::path::Path::new(&path).is_dir() {
                self.folder_path_dialog = None;
                self.add_folder_to_conversation(std::path::PathBuf::from(path));
            }
        }
        if !open || submit {
            ctx.request_repaint();
        }
    }

    pub(super) fn draw_welcome_modal(&mut self, ctx: &egui::Context) {
        if !self.welcome_modal_open {
            return;
        }
        let mut close = false;
        if draw_modal_backdrop(ctx, "welcome-modal-backdrop") {
            close = true;
        }
        egui::Window::new(self.tr("Welcome to MashFlow", "Bienvenue sur MashFlow"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(14.0)
                    .inner_margin(24.0),
            )
            .show(ctx, |ui| {
                ui.set_width(480.0);
                if Self::dialog_header(
                    ui,
                    &self.tr("Welcome to MashFlow", "Bienvenue sur MashFlow"),
                ) {
                    close = true;
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "Configure your AI provider in seconds to start building. Your API key is encrypted locally on your device.",
                        "Configurez votre fournisseur IA en quelques secondes pour commencer. Votre clé API est chiffrée localement sur votre machine.",
                    ))
                    .size(12.5)
                    .color(MUTED),
                );
                ui.add_space(14.0);

                ui.label(
                    egui::RichText::new(self.tr("1. Provider", "1. Fournisseur (connexion par icône)"))
                        .font(theme::semibold(12.5))
                        .color(TEXT_SOFT),
                );
                ui.add_space(6.0);
                let mut picked: Option<&'static str> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for info in providers::PROVIDERS {
                        let selected = self.settings_provider == info.id;
                        let brand_col = theme::provider_brand_color(info.id);
                        let (r, resp) = ui.allocate_exact_size(
                            egui::vec2(148.0, 34.0),
                            egui::Sense::click(),
                        );
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(
                            r,
                            7.0,
                            if selected {
                                egui::Color32::from_rgb(0x25, 0x22, 0x1E)
                            } else if resp.hovered() {
                                SURFACE_RAISED
                            } else {
                                egui::Color32::from_rgb(0x18, 0x18, 0x16)
                            },
                        );
                        ui.painter().rect_stroke(
                            r,
                            7.0,
                            egui::Stroke::new(
                                if selected { 1.5 } else { 1.0 },
                                if selected { GOLD } else { BORDER },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        theme::provider_icon(
                            ui.painter(),
                            info.id,
                            egui::pos2(r.left() + 15.0, r.center().y),
                            13.0,
                            brand_col,
                        );
                        ui.painter().text(
                            egui::pos2(r.left() + 28.0, r.center().y),
                            egui::Align2::LEFT_CENTER,
                            crate::model::truncate(info.label, 17),
                            if selected {
                                theme::semibold(11.5)
                            } else {
                                egui::FontId::proportional(11.5)
                            },
                            if selected { TEXT } else { TEXT_SOFT },
                        );
                        if resp.clicked() {
                            picked = Some(info.id);
                        }
                    }
                });
                if let Some(id) = picked {
                    self.settings_provider = id.to_string();
                    let next = self.settings_draft.entry_mut(id).clone();
                    self.settings_api_key = if next.api_key.is_empty() {
                        providers::try_detect_cli_or_env_token(id)
                            .map(|(tok, _)| tok)
                            .unwrap_or_default()
                    } else {
                        next.api_key
                    };
                    self.settings_model = if next.model.is_empty() {
                        providers::provider(id).default_model.to_string()
                    } else {
                        next.model
                    };
                    self.settings_base_url = next.base_url;
                }

                let info = providers::provider(&self.settings_provider);
                let is_local_prov = providers::is_local_provider(info.id);
                if is_local_prov {
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "2. Local Server URL (Strata, Ollama, LM Studio, llama.cpp, vLLM…)",
                            "2. URL du serveur local (Strata, Ollama, LM Studio, llama.cpp, vLLM…)",
                        ))
                        .font(theme::semibold(12.5))
                        .color(TEXT_SOFT),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_base_url)
                            .desired_width(f32::INFINITY)
                            .font(egui::FontId::monospace(12.0))
                            .hint_text(info.base_url),
                    );
                }

                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(if info.id == "local" {
                            self.tr(
                                "3. API Key (optional for local server)",
                                "3. Clé API (optionnelle en local)",
                            )
                        } else if info.id == "ollama" {
                            self.tr(
                                "3. API Key (optional for local Ollama)",
                                "3. Clé API (optionnelle pour Ollama local)",
                            )
                        } else {
                            self.tr("2. API Key", "2. Clé API")
                        })
                        .font(theme::semibold(12.5))
                        .color(TEXT_SOFT),
                    );
                    if info.id != "local" {
                        let (_, auth_label_fr) = providers::provider_auth_url(info.id);
                        if ui
                            .link(egui::RichText::new(format!("{auth_label_fr} ↗")).size(11.5).color(GOLD))
                            .clicked()
                        {
                            self.trigger_provider_oauth(info.id);
                        }
                        let (api_key_url, api_key_label_fr) = providers::provider_api_key_url(info.id);
                        if ui
                            .link(
                                egui::RichText::new(format!("{api_key_label_fr} ↗"))
                                    .size(11.5)
                                    .color(TEXT_SOFT),
                            )
                            .on_hover_text(api_key_url)
                            .clicked()
                        {
                            providers::open_browser_url(api_key_url);
                        }
                    }
                });
                ui.add_space(4.0);
                let welcome_key_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.settings_api_key)
                        .password(!is_local_prov)
                        .desired_width(f32::INFINITY)
                        .hint_text(if info.id == "local" {
                            "sk-local"
                        } else if info.id == "ollama" {
                            "ollama"
                        } else if info.id == "claude" {
                            "sk-ant-... / code#state"
                        } else {
                            "AIzaSy... / sk-ant-... / sk-..."
                        }),
                );
                if (welcome_key_resp.changed() || welcome_key_resp.lost_focus())
                    && info.id == "claude"
                {
                    let trimmed = self.settings_api_key.trim().to_string();
                    if providers::looks_like_claude_oauth_code(&trimmed) {
                        self.trigger_claude_code_exchange(&trimmed);
                    }
                }

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(if is_local_prov {
                        self.tr("4. Model", "4. Modèle")
                    } else {
                        self.tr("3. Model", "3. Modèle")
                    })
                    .font(theme::semibold(12.5))
                    .color(TEXT_SOFT),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings_model)
                        .desired_width(f32::INFINITY)
                        .hint_text(info.default_model),
                );

                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if Self::gold_button(ui, &self.tr("Save & Start", "Enregistrer & Démarrer")) {
                        let current = self.settings_provider.clone();
                        let entry = self.settings_draft.entry_mut(&current);
                        entry.api_key = self.settings_api_key.trim().to_string();
                        entry.model = if self.settings_model.trim().is_empty() {
                            info.default_model.to_string()
                        } else {
                            self.settings_model.trim().to_string()
                        };
                        entry.base_url = providers::normalize_custom_base_url(&self.settings_base_url);
                        self.settings_draft.active = current.clone();
                        self.llm = self.settings_draft.clone();
                        self.llm.save();
                        self.refresh_provider_models(&current, true);
                        close = true;
                        self.toast(
                            self.tr("Setup complete!", "Configuration terminée !"),
                            false,
                        );
                    }
                    ui.add_space(8.0);
                    if ui
                        .button(self.tr("Open Full Settings", "Tous les paramètres"))
                        .clicked()
                    {
                        close = true;
                        self.open_settings();
                    }
                    if ui.button(self.tr("Skip for now", "Plus tard")).clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.welcome_modal_open = false;
        }
    }

    pub(super) fn draw_project_selector_menu(&mut self, ctx: &egui::Context) {
        let menu_open_t = ctx.animate_bool_with_time(
            egui::Id::new("mashflow-proj-menu-open-anim"),
            self.project_menu_open.is_some(),
            0.16,
        );
        let sub_open_t = ctx.animate_bool_with_time(
            egui::Id::new("mashflow-proj-submenu-open-anim"),
            self.project_submenu.is_some(),
            0.16,
        );
        let Some(anchor_pos) = self.project_menu_open else {
            return;
        };
        self.ensure_github_repos_loaded(false);

        let screen = ctx.content_rect();
        let total_w = if self.project_submenu.is_some() {
            250.0 + 8.0 + 276.0
        } else {
            250.0
        };
        let base_x = anchor_pos
            .x
            .clamp(screen.left() + 12.0, (screen.right() - total_w - 12.0).max(12.0));
        let base_y = anchor_pos
            .y
            .clamp(screen.top() + 36.0, (screen.bottom() - 340.0).max(36.0));
        let menu_slide_y = (1.0 - theme::ease_out_cubic(menu_open_t)) * -6.0;

        let mut all_local: Vec<(String, String)> = self
            .ordered_local_projects()
            .into_iter()
            .map(|w| (w.name, w.path))
            .collect();
        if all_local.is_empty() {
            all_local.push((
                "MyMasha/mashflow".to_string(),
                "~/dev/MyMasha/mashflow".to_string(),
            ));
        }

        let active_ws_norm = self
            .selected_workspace
            .as_ref()
            .map(|w| crate::model::normalize_workspace_path(&w.path).to_lowercase());
        let search_q = self.project_menu_search.trim().to_lowercase();

        let displayed_recent: Vec<(String, String)> = if search_q.is_empty() {
            all_local.iter().take(3).cloned().collect()
        } else {
            all_local
                .iter()
                .filter(|(name, path)| {
                    name.to_lowercase().contains(&search_q)
                        || path.to_lowercase().contains(&search_q)
                })
                .take(5)
                .cloned()
                .collect()
        };

        let mut close_menu = false;
        let mut selected_path_action: Option<Option<String>> = None;
        let mut trigger_new_project = false;
        let mut open_github_connect = false;
        let mut clone_github_repo: Option<crate::github::RemoteRepo> = None;
        let mut clone_url_request: Option<String> = None;

        let panel_bg = SURFACE; // #1C1C1A
        let panel_border = egui::Color32::from_rgb(0x2E, 0x2E, 0x2B);
        let active_row_bg = egui::Color32::from_rgb(0x23, 0x21, 0x1F);
        let hover_row_bg = egui::Color32::from_rgb(0x24, 0x24, 0x22);

        // ── Panel 1: Primary Folder Selector (250px) — always shown first (image 3) ──
        let p1_pos = egui::pos2(base_x, base_y + menu_slide_y);
        let p1_area = egui::Area::new(egui::Id::new("mashflow-project-panel-1"))
            .fixed_pos(p1_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(panel_bg)
                    .stroke(egui::Stroke::new(1.0, panel_border))
                    .corner_radius(10.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(230.0);
                        ui.spacing_mut().item_spacing.y = 4.0;

                        // Search box
                        let search_hint = self.tr("Search a folder…", "Rechercher un dossier…");
                        egui::Frame::NONE
                            .fill(BASE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.set_width(210.0);
                                let te = egui::TextEdit::singleline(&mut self.project_menu_search)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(210.0)
                                    .font(egui::FontId::proportional(11.5))
                                    .hint_text(
                                        egui::RichText::new(search_hint)
                                            .size(11.5)
                                            .color(DIM),
                                    );
                                ui.add(te);
                            });

                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr("Recent projects", "Projets récents"))
                                .font(theme::semibold(11.0))
                                .color(DIM),
                        );

                        for (idx, (proj_name, proj_path)) in displayed_recent.iter().enumerate() {
                            let is_active = active_ws_norm
                                .as_deref()
                                .is_some_and(|a| a.eq_ignore_ascii_case(proj_path))
                                || (active_ws_norm.is_none() && idx == 0);
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(230.0, 26.0),
                                egui::Sense::click(),
                            );
                            let resp = resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(proj_path);
                            let row_t = theme::animate_hover(
                                ui.ctx(),
                                egui::Id::new(("p1-recent", idx)),
                                resp.hovered() || is_active,
                            );
                            if is_active {
                                ui.painter().rect_filled(r, 6.0, active_row_bg);
                            } else if row_t > 0.01 {
                                ui.painter().rect_filled(
                                    r,
                                    6.0,
                                    hover_row_bg.gamma_multiply(row_t),
                                );
                            }
                            let icon_r = egui::Rect::from_center_size(
                                egui::pos2(r.left() + 14.0 + row_t * 1.5, r.center().y),
                                egui::vec2(12.0, 12.0),
                            );
                            theme::folder(
                                ui.painter(),
                                icon_r,
                                if is_active { GOLD } else { MUTED },
                                false,
                            );
                            let name_font = if is_active {
                                theme::semibold(12.0)
                            } else {
                                egui::FontId::proportional(12.0)
                            };
                            let name_trunc = truncate_str_to_px(
                                ui.painter(),
                                proj_name,
                                name_font.clone(),
                                r.width() - 52.0,
                            );
                            ui.painter().text(
                                egui::pos2(r.left() + 26.0, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                name_trunc,
                                name_font,
                                if is_active { TEXT } else { TEXT_SOFT },
                            );
                            if is_active {
                                ui.painter().text(
                                    egui::pos2(r.right() - 10.0, r.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    "✓",
                                    theme::semibold(11.5),
                                    GOLD,
                                );
                            }
                            if resp.clicked() {
                                selected_path_action = Some(Some(proj_path.clone()));
                                close_menu = true;
                            }
                        }

                        ui.add_space(2.0);
                        let sep1 = ui.cursor().top();
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            sep1,
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x24, 0x24, 0x22)),
                        );
                        ui.add_space(2.0);

                        // This PC (Ce PC) ›
                        {
                            let is_sub_pc =
                                matches!(self.project_submenu, Some(ProjectSubmenu::ThisComputer));
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(230.0, 26.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_t = theme::animate_hover(
                                ui.ctx(),
                                egui::Id::new("p1-sub-pc"),
                                resp.hovered() || is_sub_pc,
                            );
                            ui.painter().rect_filled(
                                r,
                                6.0,
                                if is_sub_pc {
                                    active_row_bg
                                } else {
                                    theme::lerp_color(
                                        egui::Color32::from_rgb(0x20, 0x20, 0x1E),
                                        hover_row_bg,
                                        row_t,
                                    )
                                },
                            );
                            if is_sub_pc {
                                ui.painter().rect_stroke(
                                    r,
                                    6.0,
                                    egui::Stroke::new(
                                        1.0,
                                        egui::Color32::from_rgb(0x3D, 0x2E, 0x27),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            theme::monitor_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(r.left() + 14.0, r.center().y),
                                    egui::vec2(13.0, 13.0),
                                ),
                                if is_sub_pc || resp.hovered() {
                                    GOLD
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            ui.painter().text(
                                egui::pos2(r.left() + 26.0 + row_t * 1.5, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                self.tr("This PC", "This PC (Ce PC)"),
                                theme::semibold(12.0),
                                TEXT,
                            );
                            ui.painter().text(
                                egui::pos2(r.right() - 10.0 + row_t * 1.5, r.center().y),
                                egui::Align2::RIGHT_CENTER,
                                "›",
                                theme::semibold(12.0),
                                GOLD,
                            );
                            if resp.clicked() {
                                if is_sub_pc {
                                    self.project_submenu = None;
                                } else {
                                    self.project_submenu = Some(ProjectSubmenu::ThisComputer);
                                }
                            }
                        }

                        // GitHub ›
                        {
                            let is_sub_gh =
                                matches!(self.project_submenu, Some(ProjectSubmenu::GitHub));
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(230.0, 26.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_t = theme::animate_hover(
                                ui.ctx(),
                                egui::Id::new("p1-sub-gh"),
                                resp.hovered() || is_sub_gh,
                            );
                            ui.painter().rect_filled(
                                r,
                                6.0,
                                if is_sub_gh {
                                    active_row_bg
                                } else {
                                    theme::lerp_color(
                                        egui::Color32::from_rgb(0x20, 0x20, 0x1E),
                                        hover_row_bg,
                                        row_t,
                                    )
                                },
                            );
                            if is_sub_gh {
                                ui.painter().rect_stroke(
                                    r,
                                    6.0,
                                    egui::Stroke::new(
                                        1.0,
                                        egui::Color32::from_rgb(0x3D, 0x2E, 0x27),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            theme::github_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(r.left() + 14.0, r.center().y),
                                    egui::vec2(13.0, 13.0),
                                ),
                                if is_sub_gh || resp.hovered() {
                                    GOLD
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            ui.painter().text(
                                egui::pos2(r.left() + 26.0 + row_t * 1.5, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                "GitHub",
                                theme::semibold(12.0),
                                TEXT,
                            );
                            ui.painter().text(
                                egui::pos2(r.right() - 10.0 + row_t * 1.5, r.center().y),
                                egui::Align2::RIGHT_CENTER,
                                "›",
                                theme::semibold(12.0),
                                GOLD,
                            );
                            if resp.clicked() {
                                if is_sub_gh {
                                    self.project_submenu = None;
                                } else {
                                    self.project_submenu = Some(ProjectSubmenu::GitHub);
                                    if self.github_remotes.is_empty()
                                        || self.github_last_poll.elapsed()
                                            >= std::time::Duration::from_secs(3)
                                    {
                                        self.ensure_github_repos_loaded_ex(true, true);
                                    }
                                }
                            }
                        }

                        ui.add_space(2.0);
                        let sep2 = ui.cursor().top();
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            sep2,
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x24, 0x24, 0x22)),
                        );
                        ui.add_space(2.0);

                        // + Créer ou ouvrir un dossier…
                        {
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(230.0, 24.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 6.0, hover_row_bg);
                            }
                            theme::folder_plus(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(r.left() + 14.0, r.center().y),
                                    egui::vec2(13.0, 13.0),
                                ),
                                GOLD,
                            );
                            ui.painter().text(
                                egui::pos2(r.left() + 26.0, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                self.tr(
                                    "Create or open a folder…",
                                    "Créer ou ouvrir un dossier…",
                                ),
                                egui::FontId::proportional(11.5),
                                TEXT,
                            );
                            if resp.clicked() {
                                trigger_new_project = true;
                                close_menu = true;
                            }
                        }

                        // Aucun projet (Sandbox isolé)
                        {
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(230.0, 22.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 6.0, hover_row_bg);
                            }
                            theme::folder_off(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    egui::pos2(r.left() + 14.0, r.center().y),
                                    egui::vec2(12.5, 12.5),
                                ),
                                MUTED,
                            );
                            ui.painter().text(
                                egui::pos2(r.left() + 26.0, r.center().y),
                                egui::Align2::LEFT_CENTER,
                                self.tr(
                                    "No project (Isolated sandbox)",
                                    "Aucun projet (Sandbox isolé)",
                                ),
                                egui::FontId::proportional(11.5),
                                MUTED,
                            );
                            if resp.clicked() {
                                selected_path_action = Some(None);
                                close_menu = true;
                            }
                        }
                    });
            });

        // ── Secondary Submenu Panel (ONLY shown when user selected This PC or GitHub) ──
        let sub_slide_x = (1.0 - theme::ease_out_cubic(sub_open_t)) * -10.0;
        let sub_pos = egui::pos2(
            (base_x + 258.0 + sub_slide_x).min((screen.right() - 360.0).max(16.0)),
            base_y + menu_slide_y,
        );
        let sub_rect: Option<egui::Rect> = match self.project_submenu {
            Some(ProjectSubmenu::ThisComputer) => {
                let p2_area = egui::Area::new(egui::Id::new("mashflow-project-panel-2"))
                    .fixed_pos(sub_pos)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .fill(panel_bg)
                            .stroke(egui::Stroke::new(1.0, panel_border))
                            .corner_radius(10.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_width(268.0);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Folders on this PC (This PC)",
                                        "Dossiers sur ce PC (This PC)",
                                    ))
                                    .font(theme::semibold(11.0))
                                    .color(DIM),
                                );
                                ui.add_space(2.0);

                                // + Parcourir l'explorateur…
                                let (br_rect, br_resp) = ui.allocate_exact_size(
                                    egui::vec2(268.0, 28.0),
                                    egui::Sense::click(),
                                );
                                let br_resp =
                                    br_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(br_rect, 6.0, active_row_bg);
                                ui.painter().rect_stroke(
                                    br_rect,
                                    6.0,
                                    egui::Stroke::new(
                                        1.0,
                                        egui::Color32::from_rgb(0x3D, 0x2E, 0x27),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                theme::folder_plus(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        egui::pos2(br_rect.left() + 14.0, br_rect.center().y),
                                        egui::vec2(13.0, 13.0),
                                    ),
                                    GOLD,
                                );
                                ui.painter().text(
                                    egui::pos2(br_rect.left() + 26.0, br_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Browse Explorer…",
                                        "Parcourir l'explorateur…",
                                    ),
                                    theme::semibold(11.5),
                                    GOLD,
                                );
                                if br_resp.clicked() {
                                    trigger_new_project = true;
                                    close_menu = true;
                                }

                                ui.add_space(2.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("this-pc-sub-scroll")
                                    .max_height(216.0)
                                    .show(ui, |ui| {
                                        for (idx, (proj_name, proj_path)) in
                                            all_local.iter().enumerate()
                                        {
                                            let is_active = active_ws_norm
                                                .as_deref()
                                                .is_some_and(|a| a.eq_ignore_ascii_case(proj_path))
                                                || (active_ws_norm.is_none() && idx == 0);
                                            let (r, resp) = ui.allocate_exact_size(
                                                egui::vec2(260.0, 38.0),
                                                egui::Sense::click(),
                                            );
                                            let resp = resp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(proj_path);
                                            if is_active || resp.hovered() {
                                                ui.painter().rect_filled(r, 6.0, hover_row_bg);
                                            }
                                            theme::folder(
                                                ui.painter(),
                                                egui::Rect::from_center_size(
                                                    egui::pos2(r.left() + 14.0, r.top() + 12.0),
                                                    egui::vec2(12.5, 12.5),
                                                ),
                                                if is_active { GOLD } else { MUTED },
                                                false,
                                            );
                                            let p_font = if is_active {
                                                theme::semibold(11.5)
                                            } else {
                                                egui::FontId::proportional(11.5)
                                            };
                                            let p_name_trunc = truncate_str_to_px(
                                                ui.painter(),
                                                proj_name,
                                                p_font.clone(),
                                                r.width() - 52.0,
                                            );
                                            ui.painter().text(
                                                egui::pos2(r.left() + 26.0, r.top() + 12.0),
                                                egui::Align2::LEFT_CENTER,
                                                p_name_trunc,
                                                p_font,
                                                if is_active { TEXT } else { TEXT_SOFT },
                                            );
                                            let path_font = egui::FontId::monospace(10.0);
                                            let p_path_trunc = truncate_str_to_px(
                                                ui.painter(),
                                                proj_path,
                                                path_font.clone(),
                                                r.width() - 52.0,
                                            );
                                            ui.painter().text(
                                                egui::pos2(r.left() + 26.0, r.bottom() - 9.0),
                                                egui::Align2::LEFT_CENTER,
                                                p_path_trunc,
                                                path_font,
                                                if is_active { MUTED } else { DIM },
                                            );
                                            if is_active {
                                                ui.painter().text(
                                                    egui::pos2(r.right() - 10.0, r.center().y),
                                                    egui::Align2::RIGHT_CENTER,
                                                    "✓",
                                                    theme::semibold(11.5),
                                                    GOLD,
                                                );
                                            }
                                            if resp.clicked() {
                                                selected_path_action =
                                                    Some(Some(proj_path.clone()));
                                                close_menu = true;
                                            }
                                        }
                                    });
                            });
                    });
                Some(p2_area.response.rect)
            }
            Some(ProjectSubmenu::GitHub) => {
                let p3_area = egui::Area::new(egui::Id::new("mashflow-project-panel-3"))
                    .fixed_pos(sub_pos)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .fill(panel_bg)
                            .stroke(egui::Stroke::new(1.0, panel_border))
                            .corner_radius(10.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.set_width(332.0);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "GitHub repositories (Account & Org)",
                                            "Dépôts GitHub (Compte & Org)",
                                        ))
                                        .font(theme::semibold(11.0))
                                        .color(DIM),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if self.github_busy {
                                                ui.add(egui::Spinner::new().size(11.0).color(GOLD));
                                            } else if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("↻")
                                                            .font(theme::semibold(11.5))
                                                            .color(GOLD),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(self.tr(
                                                    "Refresh GitHub repositories now",
                                                    "Actualiser les dépôts GitHub maintenant",
                                                ))
                                                .clicked()
                                            {
                                                self.ensure_github_repos_loaded_ex(true, false);
                                            }
                                        },
                                    );
                                });
                                ui.add_space(2.0);

                                // Filter bar: Tous | Compte | Org | Privés | Publics
                                let (flt_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(332.0, 26.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(flt_rect, 6.0, BASE);
                                ui.painter().rect_stroke(
                                    flt_rect,
                                    6.0,
                                    egui::Stroke::new(1.0, BORDER),
                                    egui::StrokeKind::Inside,
                                );
                                let filter_tabs: [(u8, &str, f32, f32); 5] = [
                                    (0, "Tous", 3.0, 56.0),
                                    (4, "Compte", 61.0, 68.0),
                                    (2, "Org", 131.0, 56.0),
                                    (1, "Privés", 189.0, 68.0),
                                    (3, "Publics", 259.0, 70.0),
                                ];
                                for (fid, flabel, ox, fw) in filter_tabs {
                                    let tab_r = egui::Rect::from_min_size(
                                        egui::pos2(flt_rect.left() + ox, flt_rect.top() + 3.0),
                                        egui::vec2(fw, 20.0),
                                    );
                                    let tab_resp = ui
                                        .interact(
                                            tab_r,
                                            egui::Id::new(("gh-flt-tab", fid)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let sel = self.github_repo_filter == fid;
                                    if sel {
                                        ui.painter().rect_filled(tab_r, 4.0, hover_row_bg);
                                    }
                                    ui.painter().text(
                                        tab_r.center(),
                                        egui::Align2::CENTER_CENTER,
                                        flabel,
                                        if sel {
                                            theme::semibold(10.5)
                                        } else {
                                            egui::FontId::proportional(10.5)
                                        },
                                        if sel {
                                            if fid == 2 { GOLD } else { TEXT }
                                        } else {
                                            MUTED
                                        },
                                    );
                                    if tab_resp.clicked() {
                                        self.github_repo_filter = fid;
                                    }
                                }

                                ui.add_space(2.0);
                                let active_filter = self.github_repo_filter;
                                let filtered_repos: Vec<crate::github::RemoteRepo> = self
                                    .github_remotes
                                    .iter()
                                    .filter(|r| {
                                        let cat_ok = match active_filter {
                                            1 => r.private,
                                            2 => r.is_org,
                                            3 => !r.private,
                                            4 => !r.is_org,
                                            _ => true,
                                        };
                                        let search_ok = search_q.is_empty()
                                            || r.full_name.to_lowercase().contains(&search_q)
                                            || r.description.to_lowercase().contains(&search_q);
                                        cat_ok && search_ok
                                    })
                                    .cloned()
                                    .collect();

                                egui::ScrollArea::vertical()
                                    .id_salt("gh-submenu-repos-scroll")
                                    .max_height(198.0)
                                    .show(ui, |ui| {
                                        if !filtered_repos.is_empty() {
                                            for repo in &filtered_repos {
                                                let is_cloned =
                                                    self.github.repos.iter().any(|cfg| {
                                                        cfg.full_name
                                                            .eq_ignore_ascii_case(&repo.full_name)
                                                    });
                                                let (r, resp) = ui.allocate_exact_size(
                                                    egui::vec2(324.0, 40.0),
                                                    egui::Sense::click(),
                                                );
                                                let owner_kind =
                                                    if repo.is_org { "Org" } else { "Compte" };
                                                let vis_kind =
                                                    if repo.private { "Privé" } else { "Public" };
                                                let full_meta = format!(
                                                    "{owner_kind} · {vis_kind} · {}",
                                                    repo.default_branch
                                                );
                                                let resp = resp
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(format!(
                                                        "{}\n{}",
                                                        repo.full_name, full_meta
                                                    ));
                                                if is_cloned || resp.hovered() {
                                                    ui.painter().rect_filled(r, 6.0, hover_row_bg);
                                                }
                                                let max_name_w = (r.width() - 84.0).max(120.0);
                                                let name_font = if is_cloned {
                                                    theme::semibold(11.5)
                                                } else {
                                                    egui::FontId::proportional(11.5)
                                                };
                                                let repo_name_trunc = truncate_str_to_px(
                                                    ui.painter(),
                                                    &repo.full_name,
                                                    name_font.clone(),
                                                    max_name_w,
                                                );
                                                ui.painter().text(
                                                    egui::pos2(r.left() + 8.0, r.top() + 11.5),
                                                    egui::Align2::LEFT_CENTER,
                                                    repo_name_trunc,
                                                    name_font,
                                                    if is_cloned { TEXT } else { TEXT_SOFT },
                                                );
                                                let icon_rect = egui::Rect::from_center_size(
                                                    egui::pos2(r.left() + 13.5, r.bottom() - 10.5),
                                                    egui::vec2(11.5, 11.5),
                                                );
                                                if repo.is_org {
                                                    theme::building_org_icon(
                                                        ui.painter(),
                                                        icon_rect,
                                                        GOLD,
                                                    );
                                                } else {
                                                    theme::user_account_icon(
                                                        ui.painter(),
                                                        icon_rect,
                                                        MUTED,
                                                    );
                                                }
                                                let meta_font = egui::FontId::proportional(10.0);
                                                let meta_trunc = truncate_str_to_px(
                                                    ui.painter(),
                                                    &full_meta,
                                                    meta_font.clone(),
                                                    (r.width() - 98.0).max(100.0),
                                                );
                                                ui.painter().text(
                                                    egui::pos2(r.left() + 23.0, r.bottom() - 10.5),
                                                    egui::Align2::LEFT_CENTER,
                                                    meta_trunc,
                                                    meta_font,
                                                    if repo.is_org { GOLD } else { DIM },
                                                );
                                                // Right-aligned Cloner / Cloné ✓ badge pill
                                                let badge_rect = egui::Rect::from_center_size(
                                                    egui::pos2(r.right() - 34.0, r.center().y),
                                                    egui::vec2(56.0, 21.0),
                                                );
                                                ui.painter().rect_filled(
                                                    badge_rect,
                                                    5.0,
                                                    if is_cloned {
                                                        GREEN.gamma_multiply(0.14)
                                                    } else if resp.hovered() {
                                                        GOLD.gamma_multiply(0.18)
                                                    } else {
                                                        BASE
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    badge_rect,
                                                    5.0,
                                                    egui::Stroke::new(
                                                        1.0,
                                                        if is_cloned {
                                                            GREEN.gamma_multiply(0.45)
                                                        } else if resp.hovered() {
                                                            GOLD
                                                        } else {
                                                            BORDER
                                                        },
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                                ui.painter().text(
                                                    badge_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    if is_cloned { "Cloné ✓" } else { "Cloner" },
                                                    if is_cloned {
                                                        theme::semibold(10.0)
                                                    } else {
                                                        egui::FontId::proportional(10.0)
                                                    },
                                                    if is_cloned {
                                                        GREEN
                                                    } else if resp.hovered() {
                                                        GOLD
                                                    } else {
                                                        TEXT_SOFT
                                                    },
                                                );
                                                if resp.clicked() {
                                                    clone_github_repo = Some(repo.clone());
                                                    close_menu = true;
                                                }
                                            }
                                        } else {
                                            ui.add_space(18.0);
                                            let has_filter = self.github_repo_filter != 0
                                                || !self.project_menu_search.trim().is_empty();
                                            let has_token = !self.github.token.trim().is_empty()
                                                || (self.github.org_enabled
                                                    && !self.github.org_token.trim().is_empty());
                                            ui.vertical_centered(|ui| {
                                                let empty_msg = if has_filter {
                                                    self.tr(
                                                        "No repository matches the active filter.",
                                                        "Aucun dépôt ne correspond au filtre actif.",
                                                    )
                                                } else if has_token {
                                                    self.tr(
                                                        "No GitHub repositories found for this account.",
                                                        "Aucun dépôt GitHub trouvé pour ce compte.",
                                                    )
                                                } else {
                                                    self.tr(
                                                        "Connect your GitHub account to browse your repositories.",
                                                        "Connectez votre compte GitHub pour parcourir vos dépôts.",
                                                    )
                                                };
                                                ui.label(
                                                    egui::RichText::new(empty_msg)
                                                        .size(11.5)
                                                        .color(MUTED),
                                                );
                                                ui.add_space(8.0);
                                                if has_filter {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(self.tr(
                                                                    "Clear filter",
                                                                    "Effacer le filtre",
                                                                ))
                                                                .size(11.5)
                                                                .color(TEXT),
                                                            )
                                                            .fill(SURFACE_RAISED)
                                                            .stroke(egui::Stroke::new(1.0, BORDER))
                                                            .corner_radius(6.0)
                                                            .min_size(egui::vec2(128.0, 28.0)),
                                                        )
                                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        self.github_repo_filter = 0;
                                                        self.project_menu_search.clear();
                                                    }
                                                } else if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(self.tr(
                                                                "Connect GitHub",
                                                                "Connecter GitHub",
                                                            ))
                                                            .font(theme::semibold(11.5))
                                                            .color(BASE),
                                                        )
                                                        .fill(GOLD)
                                                        .corner_radius(6.0)
                                                        .min_size(egui::vec2(140.0, 28.0)),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    open_github_connect = true;
                                                    close_menu = true;
                                                }
                                            });
                                            ui.add_space(18.0);
                                        }
                                    });

                                ui.add_space(4.0);
                                let sep_gh = ui.cursor().top();
                                ui.painter().hline(
                                    ui.max_rect().x_range(),
                                    sep_gh,
                                    egui::Stroke::new(
                                        1.0,
                                        egui::Color32::from_rgb(0x24, 0x24, 0x22),
                                    ),
                                );
                                ui.add_space(4.0);

                                // Direct public/private GitHub URL input + Clone button
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Clone via GitHub URL (public or private):",
                                        "Cloner via une URL GitHub (public ou privé) :",
                                    ))
                                    .font(theme::semibold(10.5))
                                    .color(TEXT_SOFT),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let url_resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.github_new_repo)
                                            .desired_width(256.0)
                                            .font(egui::FontId::monospace(11.0))
                                            .hint_text("https://github.com/owner/repo"),
                                    );
                                    let enter_pressed = url_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let clone_btn = egui::Button::new(
                                        egui::RichText::new(self.tr("Clone", "Cloner"))
                                            .font(theme::semibold(11.0))
                                            .color(BASE),
                                    )
                                    .fill(GOLD)
                                    .corner_radius(6.0);
                                    if ui.add(clone_btn).clicked() || enter_pressed {
                                        let raw = self.github_new_repo.trim().to_string();
                                        if !raw.is_empty() {
                                            clone_url_request = Some(raw);
                                            close_menu = true;
                                        } else {
                                            open_github_connect = true;
                                            close_menu = true;
                                        }
                                    }
                                });

                                ui.add_space(2.0);
                                let (cl_r, cl_resp) = ui.allocate_exact_size(
                                    egui::vec2(332.0, 28.0),
                                    egui::Sense::click(),
                                );
                                let cl_resp =
                                    cl_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if cl_resp.hovered() {
                                    ui.painter().rect_filled(cl_r, 5.0, hover_row_bg);
                                }
                                theme::gear(
                                    ui.painter(),
                                    egui::pos2(cl_r.left() + 11.0, cl_r.center().y),
                                    11.5,
                                    GOLD,
                                );
                                ui.painter().text(
                                    egui::pos2(cl_r.left() + 22.0, cl_r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Configure GitHub API keys (Account & Org)…",
                                        "Configurer mes clés API GitHub (Compte & Org)…",
                                    ),
                                    egui::FontId::proportional(11.0),
                                    GOLD,
                                );
                                if cl_resp.clicked() {
                                    open_github_connect = true;
                                    close_menu = true;
                                }
                            });
                    });
                Some(p3_area.response.rect)
            }
            None => None,
        };

        let r1 = p1_area.response.rect;

        if let Some(choice) = selected_path_action {
            self.select_project_workspace(choice);
        }
        if trigger_new_project {
            self.open_folder_picker(ctx, FolderPickTarget::Workspace);
        }
        if open_github_connect {
            self.github_token_input = self.github.token.clone();
            self.github_org_token_input = self.github.org_token.clone();
            self.github_connect_modal_open = true;
        }
        if let Some(repo) = clone_github_repo {
            self.select_or_clone_github_repo(repo);
        }
        if let Some(raw_url) = clone_url_request {
            if self.clone_github_url(&raw_url) {
                self.github_new_repo.clear();
            }
        }

        let clicked_outside = !self.project_menu_just_opened
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx.input(|i| {
                i.pointer.interact_pos().is_some_and(|pos| {
                    !r1.contains(pos) && !sub_rect.is_some_and(|sr| sr.contains(pos))
                })
            });
        self.project_menu_just_opened = false;

        if close_menu || clicked_outside {
            self.project_menu_open = None;
            self.project_submenu = None;
        }
    }

    /// Popover menu opened when clicking the `[ git_branch_icon  <branch>  ▾ ]` pill.
    /// Lists the active project's Git branches (`git branch -a`), allows switching (`git checkout`)
    /// or creating a new branch (`git checkout -b`).
    pub(super) fn draw_branch_selector_menu(&mut self, ctx: &egui::Context) {
        let is_open = self.branch_menu_open.is_some();
        let open_t =
            ctx.animate_value_with_time(egui::Id::new("branch-menu-open-anim"), if is_open { 1.0 } else { 0.0 }, 0.16);
        if !is_open {
            return;
        }
        if open_t < 1.0 {
            ctx.request_repaint();
        }
        let Some(anchor) = self.branch_menu_open else {
            return;
        };
        let screen_rect = ctx.content_rect();
        let base_x = anchor.x.clamp(16.0, (screen_rect.right() - 280.0).max(16.0));
        let base_y = anchor.y.clamp(16.0, (screen_rect.bottom() - 270.0).max(16.0));
        let slide_y = (1.0 - theme::ease_out_cubic(open_t)) * -6.0;

        let panel_bg = egui::Color32::from_rgb(0x1C, 0x1C, 0x1A);
        let panel_border = egui::Color32::from_rgb(0x2E, 0x2E, 0x2B);
        let hover_row_bg = egui::Color32::from_rgb(0x26, 0x26, 0x24);
        let active_row_bg = egui::Color32::from_rgb(0x26, 0x21, 0x1E);

        let mut close_menu = false;
        let mut branch_action: Option<(String, bool)> = None;

        let area = egui::Area::new(egui::Id::new("mashflow-branch-selector-popover"))
            .fixed_pos(egui::pos2(base_x, base_y + slide_y))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(panel_bg)
                    .stroke(egui::Stroke::new(1.0, panel_border))
                    .corner_radius(10.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(252.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Project Git branches",
                                    "Branches Git du projet",
                                ))
                                .font(theme::semibold(11.0))
                                .color(DIM),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (rf_r, rf_resp) = ui.allocate_exact_size(
                                    egui::vec2(28.0, 28.0),
                                    egui::Sense::click(),
                                );
                                let rf_resp = rf_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(self.tr("Refresh branches", "Actualiser les branches"));
                                if rf_resp.hovered() {
                                    ui.painter().rect_filled(rf_r, 6.0, hover_row_bg);
                                }
                                let rf_icon_rect = egui::Rect::from_center_size(
                                    rf_r.center(),
                                    egui::vec2(16.0, 16.0),
                                );
                                theme::refresh_icon(
                                    ui.painter(),
                                    rf_icon_rect,
                                    if rf_resp.hovered() { GOLD } else { MUTED },
                                );
                                if rf_resp.clicked() {
                                    self.refresh_project_branches();
                                }
                            });
                        });

                        let hint_txt = self.tr(
                            "Filter or create a branch…",
                            "Filtrer ou créer une branche…",
                        );
                        let search_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.branch_menu_search)
                                .desired_width(252.0)
                                .font(egui::FontId::monospace(11.5))
                                .hint_text(hint_txt),
                        );
                        let q = self.branch_menu_search.trim().to_string();
                        let q_lower = q.to_ascii_lowercase();
                        let enter_pressed = search_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));

                        let filtered: Vec<String> = self
                            .project_git_branches
                            .iter()
                            .filter(|b| q_lower.is_empty() || b.to_ascii_lowercase().contains(&q_lower))
                            .cloned()
                            .collect();

                        ui.add_space(2.0);
                        egui::ScrollArea::vertical()
                            .id_salt("branch-selector-scroll")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                for branch in &filtered {
                                    let is_active = branch == &self.active_git_branch;
                                    let (r, resp) = ui.allocate_exact_size(
                                        egui::vec2(244.0, 28.0),
                                        egui::Sense::click(),
                                    );
                                    let resp = resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(branch);
                                    if is_active {
                                        ui.painter().rect_filled(r, 6.0, active_row_bg);
                                        ui.painter().rect_stroke(
                                            r,
                                            6.0,
                                            egui::Stroke::new(
                                                1.0,
                                                egui::Color32::from_rgb(0x3D, 0x2E, 0x27),
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(r, 6.0, hover_row_bg);
                                    }
                                    theme::git_branch_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(r.left() + 13.0, r.center().y),
                                            egui::vec2(12.5, 12.5),
                                        ),
                                        if is_active { GOLD } else { MUTED },
                                    );
                                    let b_font = if is_active {
                                        theme::semibold(11.5)
                                    } else {
                                        egui::FontId::monospace(11.5)
                                    };
                                    let b_trunc = truncate_str_to_px(
                                        ui.painter(),
                                        branch,
                                        b_font.clone(),
                                        r.width() - 52.0,
                                    );
                                    ui.painter().text(
                                        egui::pos2(r.left() + 26.0, r.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        b_trunc,
                                        b_font,
                                        if is_active { TEXT } else { TEXT_SOFT },
                                    );
                                    if is_active {
                                        ui.painter().text(
                                            egui::pos2(r.right() - 10.0, r.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            "✓",
                                            theme::semibold(11.5),
                                            GOLD,
                                        );
                                    }
                                    if resp.clicked() {
                                        branch_action = Some((branch.clone(), false));
                                        close_menu = true;
                                    }
                                }

                                let exact_exists = self
                                    .project_git_branches
                                    .iter()
                                    .any(|b| b.eq_ignore_ascii_case(&q));
                                if !q.is_empty() && !exact_exists {
                                    let (cr, cresp) = ui.allocate_exact_size(
                                        egui::vec2(244.0, 28.0),
                                        egui::Sense::click(),
                                    );
                                    let cresp =
                                        cresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        cr,
                                        6.0,
                                        if cresp.hovered() { hover_row_bg } else { active_row_bg },
                                    );
                                    let create_lbl = truncate_str_to_px(
                                        ui.painter(),
                                        &format!("+ Créer la branche « {q} »"),
                                        theme::semibold(11.5),
                                        cr.width() - 16.0,
                                    );
                                    ui.painter().text(
                                        egui::pos2(cr.left() + 10.0, cr.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        create_lbl,
                                        theme::semibold(11.5),
                                        GOLD,
                                    );
                                    if cresp.clicked() || enter_pressed {
                                        branch_action = Some((q.clone(), true));
                                        close_menu = true;
                                    }
                                } else if enter_pressed && !filtered.is_empty() {
                                    branch_action = Some((filtered[0].clone(), false));
                                    close_menu = true;
                                }
                            });
                    });
            });

        if let Some((target_branch, create_new)) = branch_action {
            self.switch_or_create_git_branch(&target_branch, create_new);
        }

        let menu_rect = area.response.rect;
        let clicked_outside = !self.branch_menu_just_opened
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos().is_some_and(|pos| !menu_rect.contains(pos)));
        self.branch_menu_just_opened = false;

        if close_menu || clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.branch_menu_open = None;
        }
    }

    pub(super) fn draw_github_connect_modal(&mut self, ctx: &egui::Context) {
        if !self.github_connect_modal_open {
            return;
        }
        let mut close = false;
        if draw_modal_backdrop(ctx, "github-connect-backdrop") {
            close = true;
        }
        let mut clone_url_now: Option<String> = None;
        egui::Window::new(self.tr("Connect to GitHub", "Connexion à GitHub"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(14.0)
                    .inner_margin(24.0),
            )
            .show(ctx, |ui| {
                ui.set_width(460.0);
                if Self::dialog_header(ui, &self.tr("Connect to GitHub", "Connexion à GitHub")) {
                    close = true;
                }
                ui.add_space(8.0);

                // ── Section A: Clone any public or private GitHub URL locally without requiring a token ──
                egui::Frame::NONE
                    .fill(BASE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(10.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Clone a GitHub repository via URL (Public or Private)",
                                "Cloner un dépôt via une URL GitHub (Public sans clé, ou Privé)",
                            ))
                            .font(theme::semibold(12.0))
                            .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Paste any public GitHub URL (e.g. https://github.com/owner/repo) to git clone it locally right away.",
                                "Collez n'importe quelle URL GitHub publique (ex : https://github.com/owner/repo) pour faire un git clone en local immédiatement.",
                            ))
                            .size(11.0)
                            .color(MUTED),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let url_edit = ui.add(
                                egui::TextEdit::singleline(&mut self.github_new_repo)
                                    .desired_width(310.0)
                                    .font(egui::FontId::monospace(12.0))
                                    .hint_text("https://github.com/owner/repo"),
                            );
                            let enter = url_edit.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if Self::gold_button(ui, &self.tr("Clone locally", "Cloner en local"))
                                || enter
                            {
                                clone_url_now = Some(self.github_new_repo.trim().to_string());
                            }
                        });
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                ui.label(
                    egui::RichText::new(self.tr(
                        "To list your account & organization repositories (public & private), configure your API key below:",
                        "Pour lister automatiquement les dépôts de votre Compte et de vos Organisations (publics et privés), configurez votre clé API :",
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                if self.github.token.trim().starts_with("github_pat_")
                    && !self.github_remotes.iter().any(|r| r.private)
                {
                    ui.add_space(8.0);
                    egui::Frame::NONE
                        .fill(egui::Color32::from_rgba_unmultiplied(245, 158, 11, 24))
                        .stroke(egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(245, 158, 11, 95),
                        ))
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "⚠ Your current fine-grained token (github_pat_…) only has access to public repositories. Click the link below to generate a token with private repository access pre-checked.",
                                    "⚠ Votre jeton actuel (github_pat_…) n'a accès qu'aux dépôts publics. Cliquez sur le lien ci-dessous pour générer en 1 clic un jeton avec l'accès aux dépôts privés (scope 'repo') pré-coché.",
                                ))
                                .size(11.5)
                                .color(GOLD),
                            );
                        });
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "1. Personal API Key (👤 Account)",
                        "1. Clé API (👤 Compte personnel)",
                    ))
                    .font(theme::semibold(12.0))
                    .color(TEXT),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.github_token_input)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text("ghp_... / github_pat_..."),
                );
                ui.add_space(6.0);
                if ui
                    .link(
                        egui::RichText::new(self.tr(
                            "↗ Generate a GitHub token with Private Repos pre-checked (scope: repo)",
                            "↗ Générer une clé API GitHub (Dépôts privés pré-cochés — scope : repo)",
                        ))
                        .size(11.5)
                        .color(GOLD),
                    )
                    .clicked()
                {
                    let gh_url = "https://github.com/settings/tokens/new?scopes=repo&description=MashFlow-Private-Repos";
                    providers::open_browser_url(gh_url);
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                let org_cb_label = self.tr(
                    "Include a GitHub Organization (🏢 2nd API key)",
                    "Inclure une Organisation GitHub (🏢 2e clé API)",
                );
                if ui
                    .checkbox(
                        &mut self.github.org_enabled,
                        egui::RichText::new(org_cb_label)
                            .font(theme::semibold(12.5))
                            .color(TEXT),
                    )
                    .changed()
                {
                    let _ = crate::github::save_settings(&self.github);
                }

                if self.github.org_enabled {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "2. Organization API Key (select your Organization as 'Resource owner' when creating a fine-grained token, or use a classic token with repo + read:org)",
                            "2. Clé API Organisation (sélectionnez votre Organisation dans « Resource owner » + permission Contents : Read & write)",
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.github_org_token_input)
                            .password(true)
                            .desired_width(f32::INFINITY)
                            .hint_text("github_pat_... (Organisation) / ghp_..."),
                    );
                    ui.add_space(6.0);
                    if ui
                        .link(
                            egui::RichText::new(self.tr(
                                "↗ Create Organization API Key on GitHub (choose Organization in Resource owner)",
                                "↗ Créer la 2e clé API pour l'Organisation sur GitHub (Resource owner : Organisation)",
                            ))
                            .size(11.5)
                            .color(GOLD),
                        )
                        .clicked()
                    {
                        let gh_url = "https://github.com/settings/personal-access-tokens/new";
                        providers::open_browser_url(gh_url);
                    }
                    ui.add_space(2.0);
                    if ui
                        .link(
                            egui::RichText::new(self.tr(
                                "↗ Or generate Classic Organization token (scopes: repo, read:org)",
                                "↗ Ou générer un token classique Organisation (permissions : repo, read:org)",
                            ))
                            .size(11.0)
                            .color(MUTED),
                        )
                        .clicked()
                    {
                        let gh_url = "https://github.com/settings/tokens/new?scopes=repo,read:org&description=MashFlow-Organization";
                        providers::open_browser_url(gh_url);
                    }
                }

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let save_label = if self.github_busy {
                        self.tr("Verifying…", "Vérification…")
                    } else {
                        self.tr("Save API Keys", "Enregistrer les clés API")
                    };
                    let mut save_clicked = false;
                    ui.add_enabled_ui(!self.github_busy, |ui| {
                        if Self::gold_button(ui, &save_label) {
                            save_clicked = true;
                        }
                    });
                    if save_clicked {
                        let token = self.github_token_input.trim().to_string();
                        let org_token = self.github_org_token_input.trim().to_string();
                        let has_primary = !token.is_empty();
                        let has_org = self.github.org_enabled && !org_token.is_empty();
                        if !has_primary && !has_org {
                            if !self.github_new_repo.trim().is_empty() {
                                clone_url_now = Some(self.github_new_repo.trim().to_string());
                            } else {
                                self.toast(
                                    self.tr(
                                        "Paste a GitHub URL above to clone a public repo, or enter an API key.",
                                        "Collez une URL GitHub ci-dessus pour cloner un dépôt public, ou entrez une clé API.",
                                    ),
                                    true,
                                );
                            }
                        } else {
                            if has_primary {
                                self.github.token = token.clone();
                            }
                            if self.github.org_enabled {
                                self.github.org_token = org_token.clone();
                            }
                            let _ = crate::github::save_settings(&self.github);
                            self.github_busy = true;
                            let verify_tok = if has_primary { token } else { org_token };
                            let tx = self.tx.clone();
                            let ctx_clone = self.ctx.clone();
                            std::thread::spawn(move || {
                                let res = crate::github::verify_token(&verify_tok)
                                    .map(|id| (id.login, id.name));
                                deliver(&tx, &ctx_clone, Msg::GitHubVerified(res));
                            });
                            close = true;
                        }
                    }
                    ui.add_space(8.0);
                    if ui.button(self.tr("Cancel", "Annuler")).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(raw_url) = clone_url_now {
            if self.clone_github_url(&raw_url) {
                self.github_new_repo.clear();
                close = true;
            }
        }
        if close {
            self.github_connect_modal_open = false;
        }
    }

    pub(super) fn draw_toast(&mut self, ctx: &egui::Context) {
        if self.notifications_open {
            self.draw_notifications_popover(ctx);
        }

        self.toasts
            .retain(|t| t.created.elapsed().as_secs_f32() <= t.duration);
        if self.toasts.is_empty() {
            return;
        }

        let top_base = if matches!(self.screen, Screen::Conversation(_)) {
            TITLEBAR_H + 54.0
        } else {
            TITLEBAR_H + 10.0
        };

        let snapshot = self.toasts.clone();
        let mut dismiss_ids: Vec<u64> = Vec::new();
        let mut jump_to_conv: Option<(u64, String)> = None;
        let mut needs_fast_repaint = false;
        let open_hint = self.tr("Click to open conversation →", "Cliquer pour ouvrir la conversation →");

        egui::Area::new(egui::Id::new("toast-stack-top-right"))
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, top_base])
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                for toast in &snapshot {
                    let elapsed = toast.created.elapsed().as_secs_f32();
                    let enter_t = theme::ease_out_cubic((elapsed / 0.22).clamp(0.0, 1.0));
                    let exit_start = (toast.duration - 0.28).max(0.3);
                    let exit_t = if elapsed > exit_start {
                        theme::ease_out_cubic(((toast.duration - elapsed) / 0.28).clamp(0.0, 1.0))
                    } else {
                        1.0
                    };
                    let t = enter_t.min(exit_t);
                    if elapsed < 0.26 || elapsed > exit_start - 0.04 {
                        needs_fast_repaint = true;
                    }

                    let accent = if toast.error {
                        RED
                    } else if toast.conversation_id.is_some() {
                        GOLD
                    } else {
                        GREEN
                    };

                    let card_w = 348.0;
                    let text_col_w = card_w - 86.0;
                    let body_font = egui::FontId::proportional(if toast.title.is_some() { 11.8 } else { 12.5 });
                    let body_galley = ui.painter().layout(
                        toast.text.clone(),
                        body_font,
                        if toast.title.is_some() {
                            TEXT_SOFT.gamma_multiply(t)
                        } else {
                            TEXT.gamma_multiply(t)
                        },
                        text_col_w,
                    );
                    let body_h = body_galley.size().y.clamp(16.0, 68.0);
                    let title_h = if toast.title.is_some() { 19.0 } else { 0.0 };
                    let hint_h = if toast.conversation_id.is_some() { 17.0 } else { 0.0 };
                    let card_h = (22.0 + title_h + body_h + hint_h).clamp(48.0, 118.0);

                    let (alloc_rect, _) =
                        ui.allocate_exact_size(egui::vec2(card_w, card_h), egui::Sense::hover());
                    let slide_x = (1.0 - t) * 26.0;
                    let card_rect = alloc_rect.translate(egui::vec2(slide_x, 0.0));

                    let close_rect = egui::Rect::from_center_size(
                        egui::pos2(card_rect.right() - 18.0, card_rect.top() + 18.0),
                        egui::vec2(22.0, 22.0),
                    );
                    let close_resp = ui
                        .interact(
                            close_rect,
                            egui::Id::new(("toast-close", toast.id)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);

                    let body_hit_rect = egui::Rect::from_min_max(
                        card_rect.left_top(),
                        egui::pos2(close_rect.left() - 4.0, card_rect.bottom()),
                    );
                    let card_resp = ui.interact(
                        body_hit_rect,
                        egui::Id::new(("toast-card", toast.id)),
                        if toast.conversation_id.is_some() {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    let card_resp = if toast.conversation_id.is_some() {
                        card_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    } else {
                        card_resp
                    };

                    let is_hovered = card_resp.hovered() || close_resp.hovered();

                    // Soft drop shadow
                    ui.painter().rect_filled(
                        card_rect.translate(egui::vec2(0.0, 4.0)).expand(1.0),
                        11.0,
                        egui::Color32::from_black_alpha((110.0 * t) as u8),
                    );
                    // Card surface + border
                    ui.painter().rect_filled(
                        card_rect,
                        10.0,
                        (if is_hovered { SURFACE_RAISED } else { SURFACE }).gamma_multiply(t),
                    );
                    ui.painter().rect_stroke(
                        card_rect,
                        10.0,
                        egui::Stroke::new(
                            1.0,
                            (if is_hovered {
                                accent.gamma_multiply(0.75)
                            } else {
                                BORDER_STRONG
                            })
                            .gamma_multiply(t),
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // Left vertical accent pill
                    let bar_rect = egui::Rect::from_min_max(
                        egui::pos2(card_rect.left() + 4.0, card_rect.top() + 8.0),
                        egui::pos2(card_rect.left() + 7.5, card_rect.bottom() - 8.0),
                    );
                    ui.painter()
                        .rect_filled(bar_rect, 2.0, accent.gamma_multiply(t));

                    // Status icon badge
                    let icon_center = egui::pos2(
                        card_rect.left() + 26.0,
                        if toast.title.is_some() {
                            card_rect.top() + 24.0
                        } else {
                            card_rect.center().y
                        },
                    );
                    ui.painter().circle_filled(
                        icon_center,
                        11.5,
                        accent.gamma_multiply(0.16 * t),
                    );
                    ui.painter().circle_stroke(
                        icon_center,
                        11.5,
                        egui::Stroke::new(1.0, accent.gamma_multiply(0.45 * t)),
                    );
                    let icon_col = accent.gamma_multiply(t);
                    if toast.error {
                        ui.painter().line_segment(
                            [
                                icon_center + egui::vec2(0.0, -4.5),
                                icon_center + egui::vec2(0.0, 1.2),
                            ],
                            egui::Stroke::new(1.8, icon_col),
                        );
                        ui.painter()
                            .circle_filled(icon_center + egui::vec2(0.0, 4.5), 1.1, icon_col);
                    } else {
                        ui.painter().add(egui::Shape::line(
                            vec![
                                icon_center + egui::vec2(-4.2, 0.2),
                                icon_center + egui::vec2(-1.2, 3.4),
                                icon_center + egui::vec2(4.6, -3.2),
                            ],
                            egui::Stroke::new(1.75, icon_col),
                        ));
                    }

                    // Text column
                    let text_x = card_rect.left() + 46.0;
                    let mut cur_y = if toast.title.is_some() {
                        card_rect.top() + 11.0
                    } else {
                        (card_rect.center().y - body_h * 0.5).max(card_rect.top() + 10.0)
                    };
                    if let Some(ref title) = toast.title {
                        let clean_t = crate::model::truncate(title, 36);
                        ui.painter().text(
                            egui::pos2(text_x, cur_y),
                            egui::Align2::LEFT_TOP,
                            clean_t,
                            egui::FontId::proportional(12.6),
                            TEXT.gamma_multiply(t),
                        );
                        cur_y += 18.0;
                    }
                    ui.painter()
                        .galley(egui::pos2(text_x, cur_y), body_galley, TEXT);
                    cur_y += body_h + 3.0;

                    if toast.conversation_id.is_some() {
                        ui.painter().text(
                            egui::pos2(text_x, cur_y),
                            egui::Align2::LEFT_TOP,
                            &open_hint,
                            egui::FontId::proportional(10.8),
                            GOLD.gamma_multiply(t),
                        );
                    }

                    // Close `×` button
                    if close_resp.hovered() {
                        ui.painter().rect_filled(
                            close_rect,
                            5.0,
                            SURFACE.gamma_multiply(t),
                        );
                    }
                    let c_col = if close_resp.hovered() { TEXT } else { MUTED }.gamma_multiply(t);
                    let cc = close_rect.center();
                    let cs = 3.6;
                    ui.painter().line_segment(
                        [cc + egui::vec2(-cs, -cs), cc + egui::vec2(cs, cs)],
                        egui::Stroke::new(1.4, c_col),
                    );
                    ui.painter().line_segment(
                        [cc + egui::vec2(cs, -cs), cc + egui::vec2(-cs, cs)],
                        egui::Stroke::new(1.4, c_col),
                    );

                    // Bottom countdown progress bar
                    let progress = (1.0 - (elapsed / toast.duration)).clamp(0.0, 1.0);
                    let prog_w = (card_rect.width() - 16.0) * progress;
                    if prog_w > 1.0 {
                        let prog_rect = egui::Rect::from_min_size(
                            egui::pos2(card_rect.left() + 8.0, card_rect.bottom() - 3.0),
                            egui::vec2(prog_w, 2.0),
                        );
                        ui.painter().rect_filled(
                            prog_rect,
                            1.0,
                            accent.gamma_multiply(0.65 * t),
                        );
                    }

                    if close_resp.clicked() {
                        dismiss_ids.push(toast.id);
                    } else if card_resp.clicked() {
                        if let Some(ref cid) = toast.conversation_id {
                            jump_to_conv = Some((toast.id, cid.clone()));
                        }
                    }
                }
            });

        if !dismiss_ids.is_empty() {
            self.toasts.retain(|t| !dismiss_ids.contains(&t.id));
        }
        if let Some((tid, cid)) = jump_to_conv {
            self.toasts.retain(|t| t.id != tid);
            self.show_conversation(cid);
        }

        if needs_fast_repaint {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn draw_notifications_popover(&mut self, ctx: &egui::Context) {
        let panel_w = 356.0;
        let snapshot = self.notifications.clone();
        let mut clear_all = false;
        let mut close_panel = false;
        let mut delete_id: Option<u64> = None;
        let mut open_conv: Option<String> = None;
        let mut panel_rect = egui::Rect::NOTHING;

        let hdr_title = self.tr("Notifications", "Notifications");
        let clear_lbl = self.tr("Clear all", "Tout effacer");
        let empty_lbl = self.tr("No recent notifications", "Aucune notification récente");
        let open_lbl = self.tr("Open conversation →", "Ouvrir la conversation →");

        egui::Area::new(egui::Id::new("notifications-center-popover"))
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, TITLEBAR_H + 6.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let frame = egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(150),
                    });
                let inner = frame.show(ui, |ui| {
                    ui.set_width(panel_w);

                    // Header row
                    let (hdr_rect, _) = ui.allocate_exact_size(
                        egui::vec2(panel_w, 28.0),
                        egui::Sense::hover(),
                    );
                    theme::bell_icon(
                        ui.painter(),
                        egui::pos2(hdr_rect.left() + 10.0, hdr_rect.center().y),
                        15.0,
                        GOLD,
                    );
                    ui.painter().text(
                        egui::pos2(hdr_rect.left() + 24.0, hdr_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &hdr_title,
                        egui::FontId::proportional(13.5),
                        TEXT,
                    );

                    // Count badge
                    if !snapshot.is_empty() {
                        let count_str = snapshot.len().to_string();
                        let badge_rect = egui::Rect::from_center_size(
                            egui::pos2(hdr_rect.left() + 118.0, hdr_rect.center().y),
                            egui::vec2(24.0, 18.0),
                        );
                        ui.painter().rect_filled(badge_rect, 9.0, SURFACE_RAISED);
                        ui.painter().text(
                            badge_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            count_str,
                            egui::FontId::proportional(10.8),
                            TEXT_SOFT,
                        );
                    }

                    // Close `×` button
                    let close_rect = egui::Rect::from_center_size(
                        egui::pos2(hdr_rect.right() - 14.0, hdr_rect.center().y),
                        egui::vec2(28.0, 28.0),
                    );
                    let close_resp = ui
                        .interact(
                            close_rect,
                            egui::Id::new("notif-popover-close"),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if close_resp.hovered() {
                        ui.painter().rect_filled(close_rect, 6.0, SURFACE_RAISED);
                    }
                    let cc = close_rect.center();
                    let cs = 4.0;
                    let c_col = if close_resp.hovered() { TEXT } else { MUTED };
                    ui.painter().line_segment(
                        [cc + egui::vec2(-cs, -cs), cc + egui::vec2(cs, cs)],
                        egui::Stroke::new(1.5, c_col),
                    );
                    ui.painter().line_segment(
                        [cc + egui::vec2(cs, -cs), cc + egui::vec2(-cs, cs)],
                        egui::Stroke::new(1.5, c_col),
                    );
                    if close_resp.clicked() {
                        close_panel = true;
                    }

                    // "Clear all" button
                    if !snapshot.is_empty() {
                        let clear_rect = egui::Rect::from_center_size(
                            egui::pos2(close_rect.left() - 46.0, hdr_rect.center().y),
                            egui::vec2(78.0, 22.0),
                        );
                        let clear_resp = ui
                            .interact(
                                clear_rect,
                                egui::Id::new("notif-popover-clear-all"),
                                egui::Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if clear_resp.hovered() {
                            ui.painter().rect_filled(clear_rect, 5.0, SURFACE_RAISED);
                        }
                        ui.painter().text(
                            clear_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            &clear_lbl,
                            egui::FontId::proportional(11.2),
                            if clear_resp.hovered() { TEXT } else { MUTED },
                        );
                        if clear_resp.clicked() {
                            clear_all = true;
                        }
                    }

                    ui.add_space(6.0);
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        ui.cursor().min.y,
                        egui::Stroke::new(1.0, BORDER),
                    );
                    ui.add_space(8.0);

                    if snapshot.is_empty() {
                        let (empty_rect, _) = ui.allocate_exact_size(
                            egui::vec2(panel_w, 96.0),
                            egui::Sense::hover(),
                        );
                        theme::bell_icon(
                            ui.painter(),
                            egui::pos2(empty_rect.center().x, empty_rect.center().y - 12.0),
                            22.0,
                            MUTED,
                        );
                        ui.painter().text(
                            egui::pos2(empty_rect.center().x, empty_rect.center().y + 14.0),
                            egui::Align2::CENTER_CENTER,
                            &empty_lbl,
                            egui::FontId::proportional(12.2),
                            MUTED,
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("notifications-center-scroll")
                            .max_height(340.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for item in &snapshot {
                                    let accent = if item.error {
                                        RED
                                    } else if item.conversation_id.is_some() {
                                        GOLD
                                    } else {
                                        GREEN
                                    };
                                    let row_h = if item.conversation_id.is_some() {
                                        68.0
                                    } else {
                                        54.0
                                    };
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(panel_w - 4.0, row_h),
                                        egui::Sense::hover(),
                                    );
                                    let del_rect = egui::Rect::from_center_size(
                                        egui::pos2(row_rect.right() - 14.0, row_rect.top() + 16.0),
                                        egui::vec2(18.0, 18.0),
                                    );
                                    let del_resp = ui
                                        .interact(
                                            del_rect,
                                            egui::Id::new(("notif-item-del", item.id)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let click_rect = egui::Rect::from_min_max(
                                        row_rect.left_top(),
                                        egui::pos2(del_rect.left() - 2.0, row_rect.bottom()),
                                    );
                                    let row_resp = ui.interact(
                                        click_rect,
                                        egui::Id::new(("notif-item-row", item.id)),
                                        if item.conversation_id.is_some() {
                                            egui::Sense::click()
                                        } else {
                                            egui::Sense::hover()
                                        },
                                    );
                                    let row_resp = if item.conversation_id.is_some() {
                                        row_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                                    } else {
                                        row_resp
                                    };
                                    let hovered = row_resp.hovered() || del_resp.hovered();
                                    ui.painter().rect_filled(
                                        row_rect,
                                        8.0,
                                        if hovered { SURFACE_RAISED } else { BASE },
                                    );
                                    ui.painter().rect_stroke(
                                        row_rect,
                                        8.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if hovered { BORDER_STRONG } else { BORDER },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    let bar = egui::Rect::from_min_max(
                                        egui::pos2(row_rect.left() + 3.0, row_rect.top() + 7.0),
                                        egui::pos2(row_rect.left() + 6.0, row_rect.bottom() - 7.0),
                                    );
                                    ui.painter().rect_filled(bar, 1.5, accent);

                                    ui.painter().text(
                                        egui::pos2(row_rect.left() + 14.0, row_rect.top() + 9.0),
                                        egui::Align2::LEFT_TOP,
                                        crate::model::truncate(&item.title, 34),
                                        egui::FontId::proportional(12.2),
                                        TEXT,
                                    );
                                    ui.painter().text(
                                        egui::pos2(del_rect.left() - 6.0, row_rect.top() + 10.0),
                                        egui::Align2::RIGHT_TOP,
                                        &item.timestamp,
                                        egui::FontId::proportional(10.5),
                                        MUTED,
                                    );
                                    ui.painter().text(
                                        egui::pos2(row_rect.left() + 14.0, row_rect.top() + 27.0),
                                        egui::Align2::LEFT_TOP,
                                        crate::model::truncate(&item.text, 48),
                                        egui::FontId::proportional(11.5),
                                        TEXT_SOFT,
                                    );
                                    if item.conversation_id.is_some() {
                                        ui.painter().text(
                                            egui::pos2(row_rect.left() + 14.0, row_rect.top() + 46.0),
                                            egui::Align2::LEFT_TOP,
                                            &open_lbl,
                                            egui::FontId::proportional(10.6),
                                            GOLD,
                                        );
                                    }

                                    if hovered {
                                        let dc = del_rect.center();
                                        let ds = 3.0;
                                        let dcol = if del_resp.hovered() { TEXT } else { MUTED };
                                        ui.painter().line_segment(
                                            [dc + egui::vec2(-ds, -ds), dc + egui::vec2(ds, ds)],
                                            egui::Stroke::new(1.3, dcol),
                                        );
                                        ui.painter().line_segment(
                                            [dc + egui::vec2(ds, -ds), dc + egui::vec2(-ds, ds)],
                                            egui::Stroke::new(1.3, dcol),
                                        );
                                    }

                                    if del_resp.clicked() {
                                        delete_id = Some(item.id);
                                    } else if row_resp.clicked() {
                                        if let Some(ref cid) = item.conversation_id {
                                            open_conv = Some(cid.clone());
                                        }
                                    }
                                }
                            });
                    }
                });
                panel_rect = inner.response.rect;
            });

        if clear_all {
            self.notifications.clear();
        }
        if let Some(id) = delete_id {
            self.notifications.retain(|n| n.id != id);
        }
        if let Some(cid) = open_conv {
            self.notifications_open = false;
            self.show_conversation(cid);
            return;
        }
        if close_panel {
            self.notifications_open = false;
            return;
        }
        if !self.notifications_just_opened
            && ctx.input(|i| i.pointer.any_pressed())
            && !ctx
                .input(|i| i.pointer.interact_pos())
                .map(|p| panel_rect.contains(p))
                .unwrap_or(false)
        {
            self.notifications_open = false;
        }
    }

    pub(super) fn draw_live_ai_modal(&mut self, ctx: &egui::Context) {
        if !self.live_mode_open {
            return;
        }

        let mut close_modal = false;
        if draw_modal_backdrop(ctx, "live-ai-backdrop") {
            close_modal = true;
        }
        let mut toggle_live = false;
        let mut skip_current_step = false;
        let mut replay_text: Option<String> = None;
        let mut inject_prompt: Option<String> = None;

        egui::Window::new("live-ai-mode-studio")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.2, BORDER_STRONG))
                    .corner_radius(16.0)
                    .inner_margin(20.0),
            )
            .show(ctx, |ui| {
                ui.set_width(680.0);

                // ── 1. Header ──
                ui.horizontal(|ui| {
                    let dot_col = match self.live_phase {
                        crate::speech::LiveVoicePhase::Listening => GREEN,
                        crate::speech::LiveVoicePhase::Transcribing
                        | crate::speech::LiveVoicePhase::Reasoning => GOLD,
                        crate::speech::LiveVoicePhase::Speaking => {
                            egui::Color32::from_rgb(0x58, 0xA6, 0xFF)
                        }
                        crate::speech::LiveVoicePhase::Idle => MUTED,
                    };
                    let (dot_r, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 5.0, dot_col);
                    ui.label(
                        egui::RichText::new(self.tr(
                            "Mode en Direct avec l'IA (Multi-Modèles)",
                            "Mode en Direct avec l'IA (Multi-Modèles)",
                        ))
                        .font(theme::semibold(16.0))
                        .color(TEXT),
                    );

                    let phase_badge = match self.live_phase {
                        crate::speech::LiveVoicePhase::Idle => {
                            self.tr("Ready", "Prêt")
                        }
                        crate::speech::LiveVoicePhase::Listening => {
                            self.tr("🎙️ Listening…", "🎙️ Écoute en direct…")
                        }
                        crate::speech::LiveVoicePhase::Transcribing => {
                            self.tr("⏳ Transcribing…", "⏳ Transcription STT…")
                        }
                        crate::speech::LiveVoicePhase::Reasoning => {
                            self.tr("🧠 Reasoning…", "🧠 Raisonnement IA…")
                        }
                        crate::speech::LiveVoicePhase::Speaking => {
                            self.tr("🔊 Speaking…", "🔊 Voix IA en direct…")
                        }
                    };
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(SURFACE_RAISED)
                        .stroke(egui::Stroke::new(1.0, dot_col.gamma_multiply(0.65)))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::symmetric(10, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(phase_badge)
                                    .font(theme::semibold(11.0))
                                    .color(dot_col),
                            );
                        });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (x_rect, x_resp) =
                            ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        let x_resp = x_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if x_resp.hovered() {
                            ui.painter().rect_filled(x_rect, 6.0, SURFACE_RAISED);
                        }
                        theme::x(
                            ui.painter(),
                            x_rect.center(),
                            8.5,
                            if x_resp.hovered() { TEXT } else { MUTED },
                        );
                        if x_resp.clicked() {
                            close_modal = true;
                        }
                    });
                });

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "Choose your dedicated AI models for Voice (TTS), Text (STT), and Reasoning (LLM):",
                        "Sélectionnez vos modèles dédiés pour la Voix (TTS), le Texte (STT) et le Raisonnement :",
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(10.0);

                // ── 2. Three Multi-Model Selector Cards (Voix / Texte / Raisonnement) ──
                let mut prefs_changed = false;
                ui.columns(3, |cols| {
                    // Column 0: Voix (TTS) — gradium/phonon-40m-multilingual & alternatives
                    egui::Frame::NONE
                        .fill(BASE)
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(&mut cols[0], |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("🔊 Voix (TTS)")
                                        .font(theme::semibold(12.0))
                                        .color(GOLD),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let cur_url = crate::speech::LIVE_VOICE_MODELS
                                            .iter()
                                            .find(|(id, _, _)| *id == self.prefs.live_voice_model)
                                            .map(|(_, _, u)| *u)
                                            .unwrap_or("https://huggingface.co/gradium/phonon-40m-multilingual");
                                        if !cur_url.is_empty()
                                            && ui
                                                .small_button("↗ HF")
                                                .on_hover_text(cur_url)
                                                .clicked()
                                        {
                                            open_external_url(cur_url);
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            for &(m_id, m_label, _m_url) in crate::speech::LIVE_VOICE_MODELS {
                                let selected = self.prefs.live_voice_model == m_id
                                    || (self.prefs.live_voice_model.is_empty()
                                        && m_id == "gradium/phonon-40m-multilingual");
                                let btn = egui::Button::new(
                                    egui::RichText::new(if selected {
                                        format!("✓ {m_label}")
                                    } else {
                                        m_label.to_string()
                                    })
                                    .size(11.0)
                                    .color(if selected { GOLD } else { TEXT_SOFT }),
                                )
                                .fill(if selected {
                                    egui::Color32::from_rgb(0x26, 0x22, 0x1D)
                                } else {
                                    SURFACE_RAISED
                                })
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    if selected { GOLD } else { BORDER },
                                ))
                                .corner_radius(6.0)
                                .min_size(egui::vec2(ui.available_width(), 24.0));
                                if ui.add(btn).on_hover_text(m_id).clicked() {
                                    self.prefs.live_voice_model = m_id.to_string();
                                    prefs_changed = true;
                                }
                            }
                        });

                    // Column 1: Texte (STT) — kyutai/stt-1b-en_fr & Qwen/Qwen3-ASR-1.7B
                    egui::Frame::NONE
                        .fill(BASE)
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(&mut cols[1], |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("🎙️ Texte (STT)")
                                        .font(theme::semibold(12.0))
                                        .color(GOLD),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let cur_url = crate::speech::LIVE_STT_MODELS
                                            .iter()
                                            .find(|(id, _, _)| *id == self.prefs.live_stt_model)
                                            .map(|(_, _, u)| *u)
                                            .unwrap_or("https://huggingface.co/kyutai/stt-1b-en_fr");
                                        if !cur_url.is_empty()
                                            && ui
                                                .small_button("↗ HF")
                                                .on_hover_text(cur_url)
                                                .clicked()
                                        {
                                            open_external_url(cur_url);
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            for &(m_id, m_label, _m_url) in crate::speech::LIVE_STT_MODELS {
                                let selected = self.prefs.live_stt_model == m_id
                                    || (self.prefs.live_stt_model.is_empty()
                                        && m_id == "kyutai/stt-1b-en_fr");
                                let btn = egui::Button::new(
                                    egui::RichText::new(if selected {
                                        format!("✓ {m_label}")
                                    } else {
                                        m_label.to_string()
                                    })
                                    .size(11.0)
                                    .color(if selected { GOLD } else { TEXT_SOFT }),
                                )
                                .fill(if selected {
                                    egui::Color32::from_rgb(0x26, 0x22, 0x1D)
                                } else {
                                    SURFACE_RAISED
                                })
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    if selected { GOLD } else { BORDER },
                                ))
                                .corner_radius(6.0)
                                .min_size(egui::vec2(ui.available_width(), 24.0));
                                if ui.add(btn).on_hover_text(m_id).clicked() {
                                    self.prefs.live_stt_model = m_id.to_string();
                                    prefs_changed = true;
                                }
                            }
                        });

                    // Column 2: Raisonnement (LLM) — LiquidAI/LFM3-1.7B & DeepSeek
                    egui::Frame::NONE
                        .fill(BASE)
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(&mut cols[2], |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("🧠 Raisonnement")
                                        .font(theme::semibold(12.0))
                                        .color(GOLD),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let cur_url = crate::speech::LIVE_REASONING_MODELS
                                            .iter()
                                            .find(|(id, _, _)| {
                                                *id == self.prefs.live_reasoning_model
                                            })
                                            .map(|(_, _, u)| *u)
                                            .unwrap_or("https://huggingface.co/LiquidAI/LFM3-1.7B");
                                        if !cur_url.is_empty()
                                            && ui
                                                .small_button("↗ HF")
                                                .on_hover_text(cur_url)
                                                .clicked()
                                        {
                                            open_external_url(cur_url);
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            for &(m_id, m_label, _m_url) in crate::speech::LIVE_REASONING_MODELS {
                                let selected = self.prefs.live_reasoning_model == m_id
                                    || (self.prefs.live_reasoning_model.is_empty()
                                        && m_id == "LiquidAI/LFM3-1.7B");
                                let btn = egui::Button::new(
                                    egui::RichText::new(if selected {
                                        format!("✓ {m_label}")
                                    } else {
                                        m_label.to_string()
                                    })
                                    .size(11.0)
                                    .color(if selected { GOLD } else { TEXT_SOFT }),
                                )
                                .fill(if selected {
                                    egui::Color32::from_rgb(0x26, 0x22, 0x1D)
                                } else {
                                    SURFACE_RAISED
                                })
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    if selected { GOLD } else { BORDER },
                                ))
                                .corner_radius(6.0)
                                .min_size(egui::vec2(ui.available_width(), 24.0));
                                if ui.add(btn).on_hover_text(m_id).clicked() {
                                    self.prefs.live_reasoning_model = m_id.to_string();
                                    prefs_changed = true;
                                }
                            }
                        });
                });
                if prefs_changed {
                    self.save_prefs();
                }

                ui.add_space(12.0);

                // ── 3. Interactive Live Visualizer Orb + Session Controls ──
                egui::Frame::NONE
                    .fill(BASE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(12.0)
                    .inner_margin(14.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Animated Audio Orb
                            let (orb_rect, orb_resp) = ui.allocate_exact_size(
                                egui::vec2(74.0, 74.0),
                                egui::Sense::click(),
                            );
                            let orb_resp =
                                orb_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let t = ui.input(|i| i.time) as f32;
                            let pulse = (t * 4.2).sin() * 0.5 + 0.5;
                            let level_boost = (self.live_audio_level * 18.0).clamp(0.0, 18.0);
                            let orb_col = match self.live_phase {
                                crate::speech::LiveVoicePhase::Listening => GREEN,
                                crate::speech::LiveVoicePhase::Transcribing => GOLD,
                                crate::speech::LiveVoicePhase::Reasoning => {
                                    egui::Color32::from_rgb(0xC0, 0x84, 0xFC)
                                }
                                crate::speech::LiveVoicePhase::Speaking => {
                                    egui::Color32::from_rgb(0x58, 0xA6, 0xFF)
                                }
                                crate::speech::LiveVoicePhase::Idle => GOLD,
                            };
                            if self.live_running {
                                ui.painter().circle_filled(
                                    orb_rect.center(),
                                    24.0 + pulse * 6.0 + level_boost,
                                    orb_col.gamma_multiply(0.16),
                                );
                                ui.painter().circle_stroke(
                                    orb_rect.center(),
                                    21.0 + pulse * 3.5 + level_boost * 0.6,
                                    egui::Stroke::new(1.5, orb_col.gamma_multiply(0.45)),
                                );
                                ui.ctx().request_repaint();
                            }
                            ui.painter().circle_filled(
                                orb_rect.center(),
                                20.0,
                                if self.live_running {
                                    orb_col
                                } else {
                                    SURFACE_RAISED
                                },
                            );
                            ui.painter().circle_stroke(
                                orb_rect.center(),
                                20.0,
                                egui::Stroke::new(1.2, orb_col),
                            );
                            theme::mic(
                                ui.painter(),
                                orb_rect.center(),
                                18.0,
                                if self.live_running { BASE } else { orb_col },
                            );
                            if orb_resp.clicked() {
                                toggle_live = true;
                            }

                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                let status_headline = match self.live_phase {
                                    crate::speech::LiveVoicePhase::Idle => self.tr(
                                        "Click 'Start Live' or press the microphone orb to talk in real time.",
                                        "Cliquez sur « Démarrer le Direct » ou sur l'orbe micro pour dialoguer en direct.",
                                    ),
                                    crate::speech::LiveVoicePhase::Listening => self.tr(
                                        "Speak naturally — silence auto-detects the end of your sentence.",
                                        "Parlez naturellement — la fin de votre phrase est détectée automatiquement.",
                                    ),
                                    crate::speech::LiveVoicePhase::Transcribing => self.tr(
                                        "Converting your voice into text via the selected STT model…",
                                        "Conversion de votre voix en texte avec le modèle STT sélectionné…",
                                    ),
                                    crate::speech::LiveVoicePhase::Reasoning => self.tr(
                                        "Thinking & executing PC actions with the selected Reasoning model…",
                                        "Réflexion et exécution des actions PC avec le modèle de Raisonnement…",
                                    ),
                                    crate::speech::LiveVoicePhase::Speaking => self.tr(
                                        "Synthesizing neural voice via Gradium Phonon 40M / Neural HD…",
                                        "Synthèse vocale neuronale HD (Gradium Phonon 40M / Neural HD)…",
                                    ),
                                };
                                ui.label(
                                    egui::RichText::new(status_headline)
                                        .font(theme::semibold(12.5))
                                        .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let start_label = if self.live_running {
                                        self.tr("⏹ Stop Live Mode", "⏹ Arrêter le Direct")
                                    } else {
                                        self.tr("◉ Start Live Mode", "◉ Démarrer le Direct")
                                    };
                                    let main_btn = egui::Button::new(
                                        egui::RichText::new(start_label)
                                            .font(theme::semibold(12.0))
                                            .color(if self.live_running { TEXT } else { BASE }),
                                    )
                                    .fill(if self.live_running { RED } else { GOLD })
                                    .corner_radius(8.0)
                                    .min_size(egui::vec2(156.0, 30.0));
                                    if ui.add(main_btn).clicked() {
                                        toggle_live = true;
                                    }

                                    if self.live_running
                                        && matches!(
                                            self.live_phase,
                                            crate::speech::LiveVoicePhase::Listening
                                                | crate::speech::LiveVoicePhase::Speaking
                                        )
                                    {
                                        let skip_lbl = if self.live_phase
                                            == crate::speech::LiveVoicePhase::Listening
                                        {
                                            self.tr(
                                                "✓ Send speech now",
                                                "✓ Envoyer la phrase maintenant",
                                            )
                                        } else {
                                            self.tr("⏭ Skip voice", "⏭ Passer la lecture")
                                        };
                                        let skip_btn = egui::Button::new(
                                            egui::RichText::new(skip_lbl)
                                                .size(11.5)
                                                .color(GOLD),
                                        )
                                        .fill(SURFACE_RAISED)
                                        .stroke(egui::Stroke::new(1.0, GOLD))
                                        .corner_radius(8.0)
                                        .min_size(egui::vec2(140.0, 30.0));
                                        if ui.add(skip_btn).clicked() {
                                            skip_current_step = true;
                                        }
                                    }

                                    let mut loop_enabled = self.prefs.live_continuous_loop;
                                    if ui
                                        .checkbox(
                                            &mut loop_enabled,
                                            self.tr("Continuous loop", "Boucle continue"),
                                        )
                                        .changed()
                                    {
                                        self.prefs.live_continuous_loop = loop_enabled;
                                        self.save_prefs();
                                    }

                                    if !self.live_turns.is_empty()
                                        && ui
                                            .small_button(self.tr("🗑 Clear", "🗑 Effacer"))
                                            .clicked()
                                    {
                                        self.live_turns.clear();
                                    }
                                });
                            });
                        });

                        if let Some(ref err) = self.live_error {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(format!("⚠ {err}"))
                                    .size(11.5)
                                    .color(RED),
                            );
                        }
                    });

                ui.add_space(10.0);

                // ── 4. Live Conversation Transcript ──
                egui::Frame::NONE
                    .fill(BASE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(10.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("live-ai-transcript-scroll")
                            .max_height(210.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if self.live_turns.is_empty() && self.live_pending_user.is_none() {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "No live exchanges yet. Start Live Mode or type a message below (e.g. 'Open a terminal', 'Open calculator', or ask any question).",
                                            "Aucun échange en direct pour l'instant. Démarrez le Direct ou écrivez ci-dessous (ex. : « Ouvre un terminal », « Ouvre la calculatrice », ou posez n'importe quelle question).",
                                        ))
                                        .size(12.0)
                                        .color(DIM),
                                    );
                                }
                                for (idx, turn) in self.live_turns.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "🎙️ Vous : {}",
                                                turn.user_text
                                            ))
                                            .font(theme::semibold(12.0))
                                            .color(TEXT),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button(
                                                        self.tr("↗ To Chat", "↗ Vers le chat"),
                                                    )
                                                    .on_hover_text(self.tr(
                                                        "Insert into composer",
                                                        "Insérer dans le prompt du chat",
                                                    ))
                                                    .clicked()
                                                {
                                                    inject_prompt = Some(turn.user_text.clone());
                                                }
                                            },
                                        );
                                    });
                                    if !turn.reasoning.trim().is_empty() {
                                        let has_action = turn.reasoning.contains('⚡');
                                        let hdr_label = if has_action {
                                            format!(
                                                "⚡ Actions PC & Raisonnement ({})",
                                                turn.model_used
                                            )
                                        } else {
                                            format!("🧠 Raisonnement ({})", turn.model_used)
                                        };
                                        egui::CollapsingHeader::new(
                                            egui::RichText::new(hdr_label)
                                                .size(11.0)
                                                .color(if has_action { GREEN } else { MUTED }),
                                        )
                                        .id_salt(("live-turn-think", idx))
                                        .default_open(has_action)
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(&turn.reasoning)
                                                    .size(11.0)
                                                    .color(if has_action { TEXT } else { DIM }),
                                            );
                                        });
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "🔊 IA ({}) : {}",
                                                turn.model_used, turn.reply
                                            ))
                                            .size(12.0)
                                            .color(GOLD),
                                        );
                                        if ui
                                            .add_enabled(
                                                !self.live_tts_playing,
                                                egui::Button::new("🔊")
                                                    .min_size(egui::vec2(28.0, 28.0)),
                                            )
                                            .on_hover_text(self.tr(
                                                "Replay voice (TTS)",
                                                "Réécouter la voix (TTS)",
                                            ))
                                            .clicked()
                                        {
                                            replay_text = Some(turn.reply.clone());
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);
                                }
                                if let Some(ref pending) = self.live_pending_user {
                                    ui.label(
                                        egui::RichText::new(format!("🎙️ Vous : {pending}"))
                                            .font(theme::semibold(12.0))
                                            .color(TEXT),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(12.0).color(GOLD));
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "AI is reasoning…",
                                                "Raisonnement en cours…",
                                            ))
                                            .size(11.5)
                                            .color(GOLD),
                                        );
                                    });
                                }
                            });
                    });

                ui.add_space(8.0);

                // ── 5. Direct Text Input Bar (test Reasoning + Phonon TTS directly) ──
                let mut trigger_send_text = false;
                let direct_hint = self.tr(
                    "Or type a message in Live Mode to hear LFM3-1.7B / DeepSeek reply out loud…",
                    "Ou écrivez un message en direct pour entendre LFM3-1.7B / DeepSeek répondre à voix haute…",
                );
                let speak_btn_label = self.tr("Speak 🔊", "Parler 🔊");
                let can_speak = !self.live_text_input.trim().is_empty()
                    && self.live_pending_user.is_none();
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.live_text_input)
                            .hint_text(egui::RichText::new(direct_hint).color(DIM))
                            .desired_width(ui.available_width() - 96.0)
                            .font(egui::FontId::proportional(13.0)),
                    );
                    if can_speak
                        && resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        trigger_send_text = true;
                    }
                    let send_btn = egui::Button::new(
                        egui::RichText::new(speak_btn_label)
                            .font(theme::semibold(12.0))
                            .color(if can_speak { BASE } else { DIM }),
                    )
                    .fill(if can_speak { GOLD } else { SURFACE_RAISED })
                    .corner_radius(7.0)
                    .min_size(egui::vec2(86.0, 28.0));
                    if ui.add_enabled(can_speak, send_btn).clicked() {
                        trigger_send_text = true;
                    }
                });
                if trigger_send_text && can_speak {
                    self.send_live_text_turn();
                }
            });

        if toggle_live {
            if self.live_running {
                self.stop_live_session();
            } else {
                self.start_live_session();
            }
        }
        if skip_current_step {
            if self.live_phase == crate::speech::LiveVoicePhase::Listening {
                self.live_skip_turn.store(true, Ordering::Relaxed);
            } else {
                self.stop_live_session();
            }
        }
        if let Some(txt) = replay_text {
            self.stop_live_tts();
            let voice_model = if self.prefs.live_voice_model.trim().is_empty() {
                "gradium/phonon-40m-multilingual".to_string()
            } else {
                self.prefs.live_voice_model.trim().to_string()
            };
            let lang = self.tr("en", "fr");
            let cancel = Arc::new(AtomicBool::new(false));
            let skip = Arc::new(AtomicBool::new(false));
            self.live_tts_cancel = Some(cancel.clone());
            self.live_tts_playing = true;
            let generation = self.live_tts_gen;
            let tx = self.tx.clone();
            let ctx_clone = self.ctx.clone();
            std::thread::spawn(move || {
                let _ = crate::speech::speak_with_phonon_or_fallback(
                    &txt,
                    &voice_model,
                    &lang,
                    &cancel,
                    &skip,
                );
                deliver(&tx, &ctx_clone, Msg::LiveTtsFinished(generation));
            });
        }
        if let Some(prompt) = inject_prompt {
            if matches!(self.screen, Screen::Conversation(_)) {
                self.chat_input = prompt;
            } else {
                self.composer = prompt;
            }
            self.toast(
                self.tr(
                    "Inserted into chat prompt.",
                    "Phrase insérée dans le prompt du chat.",
                ),
                false,
            );
        }
        if close_modal {
            self.stop_live_tts();
            self.stop_live_session();
            self.live_mode_open = false;
        }
    }
}

