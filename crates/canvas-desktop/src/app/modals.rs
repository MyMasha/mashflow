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
                    self.open_folder_picker(ctx, false);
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
        let mut action: Option<CommandAction> = None;
        egui::Window::new(self.t("COMMAND_MENU$ARIA_LABEL"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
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
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.command_query)
                        .id(input_id)
                        .frame(egui::Frame::NONE)
                        .hint_text(egui::RichText::new(placeholder).color(DIM))
                        .desired_width(f32::INFINITY)
                        .font(egui::FontId::proportional(16.0)),
                );
                if self.command_focus {
                    response.request_focus();
                    self.command_focus = false;
                }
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
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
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
            egui::Window::new(self.tr("Open workspace", "Ouvrir l'espace de travail"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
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
                    if field_resp.clicked() {
                        self.workspace_menu_open = !self.workspace_menu_open;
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
                        egui::Area::new(egui::Id::new("workspace-menu"))
                            .fixed_pos(field.left_bottom() + egui::vec2(0.0, 6.0))
                            .order(egui::Order::Foreground)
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
                        if let Some(path) = picked {
                            self.workspace_pick = if path.is_empty() { None } else { Some(path) };
                            self.workspace_menu_open = false;
                        }
                        if add_folder {
                            self.open_folder_picker(ctx, false);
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
            egui::Window::new(self.tr("Add plugins", "Ajouter des plugins"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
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
                    for p in store::installed_folder("plugins") {
                        if !all_plugins.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                            all_plugins.push(p);
                        }
                    }
                    for e in store::installed_folder("extensions") {
                        if !all_plugins.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
                            all_plugins.push(e);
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
            egui::Window::new(self.tr("Configure tools", "Configurer les outils"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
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
                    egui::ComboBox::from_id_salt("tools-preset")
                        .width(ui.available_width())
                        .selected_text(self.tr("Standard tools", "Outils standard"))
                        .show_ui(ui, |ui| {
                            let _ = ui.selectable_label(true, self.tr("Standard tools", "Outils standard"));
                        });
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
                    for tool in crate::tools::definitions() {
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
                        ui.label(
                            egui::RichText::new(self.tr("Standard tools", "Outils standard"))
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
            egui::Window::new(self.tr("Voice input", "Saisie vocale"))
                .collapsible(false)
                .resizable(false)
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
            egui::Window::new(self.tr("About", "A propos"))
                .collapsible(false)
                .resizable(false)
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
            let mut open = true;
            egui::Window::new(self.i18n.t("BUTTON$RENAME"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.rename_text)
                            .desired_width(f32::INFINITY),
                    );
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let title = self.rename_text.trim().to_string();
                        self.rename(id.clone(), title);
                        self.rename = None;
                    }
                    ui.horizontal(|ui| {
                        if ui.button(self.i18n.t("BUTTON$CANCEL")).clicked() {
                            self.rename = None;
                        }
                        if ui.button(self.i18n.t("BUTTON$SAVE")).clicked() {
                            let title = self.rename_text.trim().to_string();
                            self.rename(id.clone(), title);
                            self.rename = None;
                        }
                    });
                });
            if !open {
                self.rename = None;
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
                    self.tr("Rewind & File Checkpoints", "Revenir à ce message (Time-Travel)"),
                    self.tr(
                        "Choose whether to restore modified files to their checkpoint state at this message, or only rewind the chat history.",
                        "Choisissez si vous souhaitez aussi restaurer les fichiers modifiés (Checkpoints automatiques) à leur état exact à ce message, ou rembobiner uniquement le chat.",
                    ),
                    self.tr("💬 Chat only", "💬 Rembobiner uniquement le chat"),
                    true,
                ),
            };
            let mut open = true;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.label(egui::RichText::new(message).size(13.0).color(MUTED));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.i18n.t("BUTTON$CANCEL")).clicked() {
                            self.confirm = None;
                        }
                        if let ConfirmKind::Rewind { id, event_id } = confirm.clone() {
                            let restore_btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(self.tr(
                                        "⏪ Restore files + Rewind",
                                        "⏪ Restaurer les fichiers + Rembobiner",
                                    ))
                                    .color(BASE),
                                )
                                .fill(GOLD),
                            );
                            if restore_btn.clicked() {
                                match store::restore_checkpoints_and_truncate_after(&id, &event_id) {
                                    Ok(restored_files) => {
                                        self.show_conversation(id);
                                        self.refresh_git();
                                        self.toast(
                                            format!(
                                                "Rembobiné + {} fichier(s) restauré(s) depuis les checkpoints.",
                                                restored_files.1
                                            ),
                                            false,
                                        );
                                    }
                                    Err(err) => self.toast(err, true),
                                }
                                self.confirm = None;
                            }
                        }
                        let button = ui.add(
                            egui::Button::new(egui::RichText::new(confirm_label).color(BASE))
                                .fill(if danger { RED } else { ACCENT }),
                        );
                        if button.clicked() {
                            match confirm.clone() {
                                ConfirmKind::Delete { id, .. } => self.delete(id),
                                ConfirmKind::Archive { id, .. } => self.archive(id),
                                ConfirmKind::Stop { id } => self.pause(id),
                                ConfirmKind::Rewind { id, event_id } => {
                                    match store::truncate_after(&id, &event_id) {
                                        Ok(_) => {
                                            self.show_conversation(id);
                                            self.toast(
                                                self.tr(
                                                    "Rewound to this message.",
                                                    "Retour a ce message effectue.",
                                                ),
                                                false,
                                            );
                                        }
                                        Err(error) => self.toast(error, true),
                                    }
                                }
                            }
                            self.confirm = None;
                        }
                    });
                });
            if !open {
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
        let mut submit = false;
        let mut browse = false;
        egui::Window::new(self.tr("Add a folder for the agent", "Ajouter un dossier pour l'agent"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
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
            self.open_folder_picker(ctx, true);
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
        egui::Window::new(self.tr("Welcome to MashFlow", "Bienvenue sur MashFlow"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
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
                    egui::RichText::new(self.tr("1. Provider", "1. Fournisseur"))
                        .font(theme::semibold(12.5))
                        .color(TEXT_SOFT),
                );
                ui.add_space(4.0);
                let mut picked: Option<&'static str> = None;
                ui.horizontal_wrapped(|ui| {
                    for info in providers::PROVIDERS {
                        let selected = self.settings_provider == info.id;
                        let btn = egui::Button::new(
                            egui::RichText::new(info.label).size(12.0).color(if selected {
                                egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
                            } else {
                                TEXT_SOFT
                            }),
                        )
                        .fill(if selected { GOLD } else { SURFACE_RAISED })
                        .corner_radius(6.0);
                        if ui.add(btn).clicked() {
                            picked = Some(info.id);
                        }
                    }
                });
                if let Some(id) = picked {
                    self.settings_provider = id.to_string();
                    let next = self.settings_draft.entry_mut(id).clone();
                    self.settings_api_key = next.api_key;
                    self.settings_model = if next.model.is_empty() {
                        providers::provider(id).default_model.to_string()
                    } else {
                        next.model
                    };
                    self.settings_base_url = next.base_url;
                }

                let info = providers::provider(&self.settings_provider);
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(if info.id == "ollama" {
                        self.tr("2. API Key (optional for local Ollama)", "2. Clé API (optionnelle pour Ollama local)")
                    } else {
                        self.tr("2. API Key", "2. Clé API")
                    })
                    .font(theme::semibold(12.5))
                    .color(TEXT_SOFT),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings_api_key)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text(if info.id == "ollama" {
                            "ollama"
                        } else {
                            "sk-..."
                        }),
                );

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(self.tr("3. Model", "3. Modèle"))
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
                        entry.base_url = self.settings_base_url.trim().to_string();
                        self.settings_draft.active = current;
                        self.llm = self.settings_draft.clone();
                        self.llm.save();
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
        let Some(anchor_pos) = self.project_menu_open else {
            return;
        };
        let screen = ctx.content_rect();
        let menu_w = 236.0;
        let clamped_pos = egui::pos2(
            anchor_pos
                .x
                .clamp(screen.left() + 8.0, (screen.right() - menu_w - 8.0).max(8.0)),
            anchor_pos
                .y
                .clamp(screen.top() + 36.0, (screen.bottom() - 280.0).max(36.0)),
        );

        let all_local: Vec<(String, String)> = self
            .ordered_local_projects()
            .into_iter()
            .map(|w| (w.name, w.path))
            .collect();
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
                .take(8)
                .cloned()
                .collect()
        };

        let mut close_menu = false;
        let mut selected_path_action: Option<Option<String>> = None;
        let mut trigger_new_project = false;
        let mut open_github_connect = false;
        let mut clone_github_repo: Option<crate::github::RemoteRepo> = None;
        let mut refresh_github = false;
        let mut this_computer_row_y = clamped_pos.y + 130.0;
        let mut github_row_y = clamped_pos.y + 162.0;

        let menu_bg = egui::Color32::from_rgb(0x16, 0x16, 0x18);
        let row_hover_bg = egui::Color32::from_rgb(0x28, 0x28, 0x2C);

        let main_area = egui::Area::new(egui::Id::new("mashflow-project-selector-menu"))
            .fixed_pos(clamped_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(menu_bg)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(0, 6))
                    .show(ui, |ui| {
                        ui.set_width(menu_w);
                        ui.spacing_mut().item_spacing.y = 0.0;

                        // ── Search Projects bar ──
                        ui.allocate_ui_with_layout(
                            egui::vec2(menu_w, 30.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add_space(12.0);
                                let (icon_r, _) = ui.allocate_exact_size(
                                    egui::vec2(14.0, 14.0),
                                    egui::Sense::hover(),
                                );
                                theme::search(ui.painter(), icon_r.center(), 13.0, MUTED);
                                ui.add_space(6.0);
                                let te = egui::TextEdit::singleline(&mut self.project_menu_search)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(menu_w - 44.0)
                                    .font(egui::FontId::proportional(12.5))
                                    .hint_text(
                                        egui::RichText::new("Search Projects")
                                            .size(12.5)
                                            .color(MUTED),
                                    );
                                ui.add(te);
                            },
                        );

                        ui.add_space(4.0);
                        let sep1_y = ui.cursor().top();
                        ui.painter()
                            .hline(ui.max_rect().x_range(), sep1_y, egui::Stroke::new(1.0, BORDER));
                        ui.add_space(6.0);

                        // ── Recent header ──
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.label(
                                egui::RichText::new(if search_q.is_empty() {
                                    "Recent"
                                } else {
                                    "Results"
                                })
                                .size(11.5)
                                .color(MUTED),
                            );
                        });
                        ui.add_space(4.0);

                        if displayed_recent.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "No matching projects",
                                        "Aucun projet trouvé",
                                    ))
                                    .size(12.0)
                                    .color(DIM),
                                );
                            });
                            ui.add_space(4.0);
                        } else {
                            for (proj_name, proj_path) in &displayed_recent {
                                let is_active = active_ws_norm
                                    .as_deref()
                                    .is_some_and(|a| a.eq_ignore_ascii_case(proj_path));
                                let (row_outer, resp) = ui.allocate_exact_size(
                                    egui::vec2(menu_w, 30.0),
                                    egui::Sense::click(),
                                );
                                let resp = resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(proj_path);
                                let row_inner = row_outer.shrink2(egui::vec2(6.0, 1.0));
                                if resp.hovered() {
                                    ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                                }
                                let icon_rect = egui::Rect::from_center_size(
                                    egui::pos2(row_inner.left() + 14.0, row_inner.center().y),
                                    egui::vec2(15.0, 15.0),
                                );
                                theme::folder(
                                    ui.painter(),
                                    icon_rect,
                                    if is_active || resp.hovered() {
                                        TEXT
                                    } else {
                                        TEXT_SOFT
                                    },
                                    false,
                                );
                                let name_galley = truncate_text_to_px(
                                    ui.painter(),
                                    proj_name,
                                    if is_active {
                                        theme::semibold(13.0)
                                    } else {
                                        egui::FontId::proportional(13.0)
                                    },
                                    if is_active || resp.hovered() {
                                        TEXT
                                    } else {
                                        TEXT_SOFT
                                    },
                                    row_inner.width() - 56.0,
                                );
                                ui.painter().galley(
                                    egui::pos2(
                                        row_inner.left() + 30.0,
                                        row_inner.center().y - name_galley.size().y * 0.5,
                                    ),
                                    name_galley,
                                    if is_active || resp.hovered() {
                                        TEXT
                                    } else {
                                        TEXT_SOFT
                                    },
                                );
                                if is_active {
                                    theme::check(
                                        ui.painter(),
                                        egui::pos2(row_inner.right() - 14.0, row_inner.center().y),
                                        11.0,
                                        TEXT,
                                    );
                                }
                                if resp.clicked() {
                                    selected_path_action = Some(Some(proj_path.clone()));
                                    close_menu = true;
                                }
                            }
                        }

                        ui.add_space(4.0);
                        let sep2_y = ui.cursor().top();
                        ui.painter()
                            .hline(ui.max_rect().x_range(), sep2_y, egui::Stroke::new(1.0, BORDER));
                        ui.add_space(4.0);

                        // ── This Computer › ──
                        {
                            let sub_active =
                                self.project_submenu == Some(ProjectSubmenu::ThisComputer);
                            let (row_outer, resp) = ui.allocate_exact_size(
                                egui::vec2(menu_w, 30.0),
                                egui::Sense::click(),
                            );
                            this_computer_row_y = row_outer.top();
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_inner = row_outer.shrink2(egui::vec2(6.0, 1.0));
                            if resp.hovered() || sub_active {
                                ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                            }
                            if resp.hovered() || resp.clicked() {
                                if self.project_submenu != Some(ProjectSubmenu::ThisComputer) {
                                    self.project_submenu = Some(ProjectSubmenu::ThisComputer);
                                    self.project_submenu_search.clear();
                                }
                            }
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(row_inner.left() + 14.0, row_inner.center().y),
                                egui::vec2(15.0, 15.0),
                            );
                            theme::monitor_icon(
                                ui.painter(),
                                icon_rect,
                                if resp.hovered() || sub_active {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            ui.painter().text(
                                egui::pos2(row_inner.left() + 30.0, row_inner.center().y),
                                egui::Align2::LEFT_CENTER,
                                "This Computer",
                                if sub_active {
                                    theme::semibold(13.0)
                                } else {
                                    egui::FontId::proportional(13.0)
                                },
                                if resp.hovered() || sub_active {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            theme::chevron(
                                ui.painter(),
                                egui::pos2(row_inner.right() - 12.0, row_inner.center().y),
                                7.5,
                                MUTED,
                                theme::Chevron::Right,
                            );
                        }

                        // ── GitHub › (right below This Computer) ──
                        {
                            let sub_active = self.project_submenu == Some(ProjectSubmenu::GitHub);
                            let (row_outer, resp) = ui.allocate_exact_size(
                                egui::vec2(menu_w, 30.0),
                                egui::Sense::click(),
                            );
                            github_row_y = row_outer.top();
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_inner = row_outer.shrink2(egui::vec2(6.0, 1.0));
                            if resp.hovered() || sub_active {
                                ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                            }
                            if resp.hovered() || resp.clicked() {
                                if self.project_submenu != Some(ProjectSubmenu::GitHub) {
                                    self.project_submenu = Some(ProjectSubmenu::GitHub);
                                    self.project_submenu_search.clear();
                                    self.ensure_github_repos_loaded(false);
                                }
                            }
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(row_inner.left() + 14.0, row_inner.center().y),
                                egui::vec2(15.0, 15.0),
                            );
                            theme::github_icon(
                                ui.painter(),
                                icon_rect,
                                if resp.hovered() || sub_active {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            ui.painter().text(
                                egui::pos2(row_inner.left() + 30.0, row_inner.center().y),
                                egui::Align2::LEFT_CENTER,
                                "GitHub",
                                if sub_active {
                                    theme::semibold(13.0)
                                } else {
                                    egui::FontId::proportional(13.0)
                                },
                                if resp.hovered() || sub_active {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            theme::chevron(
                                ui.painter(),
                                egui::pos2(row_inner.right() - 12.0, row_inner.center().y),
                                7.5,
                                MUTED,
                                theme::Chevron::Right,
                            );
                        }

                        ui.add_space(4.0);
                        let sep3_y = ui.cursor().top();
                        ui.painter()
                            .hline(ui.max_rect().x_range(), sep3_y, egui::Stroke::new(1.0, BORDER));
                        ui.add_space(4.0);

                        // ── New Project ──
                        {
                            let (row_outer, resp) = ui.allocate_exact_size(
                                egui::vec2(menu_w, 30.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_inner = row_outer.shrink2(egui::vec2(6.0, 1.0));
                            if resp.hovered() {
                                ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                            }
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(row_inner.left() + 14.0, row_inner.center().y),
                                egui::vec2(15.0, 15.0),
                            );
                            theme::folder_plus(
                                ui.painter(),
                                icon_rect,
                                if resp.hovered() { TEXT } else { TEXT_SOFT },
                            );
                            ui.painter().text(
                                egui::pos2(row_inner.left() + 30.0, row_inner.center().y),
                                egui::Align2::LEFT_CENTER,
                                "New Project",
                                egui::FontId::proportional(13.0),
                                if resp.hovered() { TEXT } else { TEXT_SOFT },
                            );
                            if resp.clicked() {
                                trigger_new_project = true;
                                close_menu = true;
                            }
                        }

                        ui.add_space(4.0);
                        let sep4_y = ui.cursor().top();
                        ui.painter()
                            .hline(ui.max_rect().x_range(), sep4_y, egui::Stroke::new(1.0, BORDER));
                        ui.add_space(4.0);

                        // ── No Project ──
                        {
                            let is_no_proj = self.selected_workspace.is_none();
                            let (row_outer, resp) = ui.allocate_exact_size(
                                egui::vec2(menu_w, 30.0),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let row_inner = row_outer.shrink2(egui::vec2(6.0, 1.0));
                            if resp.hovered() {
                                ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                            }
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(row_inner.left() + 14.0, row_inner.center().y),
                                egui::vec2(15.0, 15.0),
                            );
                            theme::folder_off(
                                ui.painter(),
                                icon_rect,
                                if is_no_proj || resp.hovered() {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            ui.painter().text(
                                egui::pos2(row_inner.left() + 30.0, row_inner.center().y),
                                egui::Align2::LEFT_CENTER,
                                "No Project",
                                if is_no_proj {
                                    theme::semibold(13.0)
                                } else {
                                    egui::FontId::proportional(13.0)
                                },
                                if is_no_proj || resp.hovered() {
                                    TEXT
                                } else {
                                    TEXT_SOFT
                                },
                            );
                            if is_no_proj {
                                theme::check(
                                    ui.painter(),
                                    egui::pos2(row_inner.right() - 14.0, row_inner.center().y),
                                    11.0,
                                    TEXT,
                                );
                            }
                            if resp.clicked() {
                                selected_path_action = Some(None);
                                close_menu = true;
                            }
                        }
                    });
            });

        let main_rect = main_area.response.rect;
        let mut sub_rect: Option<egui::Rect> = None;

        // ── Secondary Flyout Submenu (Image 2: This Computer / GitHub) ──
        if let Some(sub) = self.project_submenu {
            let sub_w = match sub {
                ProjectSubmenu::ThisComputer => 248.0,
                ProjectSubmenu::GitHub => 308.0,
            };
            let target_y = match sub {
                ProjectSubmenu::ThisComputer => this_computer_row_y - 6.0,
                ProjectSubmenu::GitHub => github_row_y - 6.0,
            };
            let sub_x = if main_rect.right() + 4.0 + sub_w <= screen.right() - 8.0 {
                main_rect.right() + 4.0
            } else {
                (main_rect.left() - sub_w - 4.0).max(screen.left() + 8.0)
            };
            let sub_y = target_y.clamp(screen.top() + 36.0, (screen.bottom() - 320.0).max(36.0));

            let sub_area = egui::Area::new(egui::Id::new("mashflow-project-selector-submenu"))
                .fixed_pos(egui::pos2(sub_x, sub_y))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(menu_bg)
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::symmetric(0, 6))
                        .show(ui, |ui| {
                            ui.set_width(sub_w);
                            ui.spacing_mut().item_spacing.y = 0.0;

                            match sub {
                                ProjectSubmenu::ThisComputer => {
                                    // Search Projects...
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(sub_w, 30.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add_space(12.0);
                                            let (icon_r, _) = ui.allocate_exact_size(
                                                egui::vec2(14.0, 14.0),
                                                egui::Sense::hover(),
                                            );
                                            theme::search(
                                                ui.painter(),
                                                icon_r.center(),
                                                13.0,
                                                MUTED,
                                            );
                                            ui.add_space(6.0);
                                            let te = egui::TextEdit::singleline(
                                                &mut self.project_submenu_search,
                                            )
                                            .frame(egui::Frame::NONE)
                                            .desired_width(sub_w - 44.0)
                                            .font(egui::FontId::proportional(12.5))
                                            .hint_text(
                                                egui::RichText::new("Search Projects...")
                                                    .size(12.5)
                                                    .color(MUTED),
                                            );
                                            ui.add(te);
                                        },
                                    );
                                    ui.add_space(4.0);
                                    let sep_y = ui.cursor().top();
                                    ui.painter().hline(
                                        ui.max_rect().x_range(),
                                        sep_y,
                                        egui::Stroke::new(1.0, BORDER),
                                    );
                                    ui.add_space(4.0);

                                    let sub_q = self.project_submenu_search.trim().to_lowercase();
                                    let filtered_all: Vec<(String, String)> = all_local
                                        .iter()
                                        .filter(|(name, path)| {
                                            sub_q.is_empty()
                                                || name.to_lowercase().contains(&sub_q)
                                                || path.to_lowercase().contains(&sub_q)
                                        })
                                        .cloned()
                                        .collect();

                                    egui::ScrollArea::vertical()
                                        .id_salt("this-computer-projects-scroll")
                                        .max_height(280.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.set_width(sub_w);
                                            if filtered_all.is_empty() {
                                                ui.add_space(6.0);
                                                ui.horizontal(|ui| {
                                                    ui.add_space(14.0);
                                                    ui.label(
                                                        egui::RichText::new(self.tr(
                                                            "No projects found",
                                                            "Aucun projet trouvé",
                                                        ))
                                                        .size(12.0)
                                                        .color(DIM),
                                                    );
                                                });
                                                ui.add_space(6.0);
                                            }
                                            for (proj_name, proj_path) in &filtered_all {
                                                let is_active = active_ws_norm
                                                    .as_deref()
                                                    .is_some_and(|a| {
                                                        a.eq_ignore_ascii_case(proj_path)
                                                    });
                                                let (row_outer, resp) = ui.allocate_exact_size(
                                                    egui::vec2(sub_w, 30.0),
                                                    egui::Sense::click(),
                                                );
                                                let resp = resp
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(proj_path);
                                                let row_inner =
                                                    row_outer.shrink2(egui::vec2(6.0, 1.0));
                                                if resp.hovered() {
                                                    ui.painter()
                                                        .rect_filled(row_inner, 6.0, row_hover_bg);
                                                }
                                                let icon_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        row_inner.left() + 14.0,
                                                        row_inner.center().y,
                                                    ),
                                                    egui::vec2(15.0, 15.0),
                                                );
                                                theme::folder(
                                                    ui.painter(),
                                                    icon_rect,
                                                    if is_active || resp.hovered() {
                                                        TEXT
                                                    } else {
                                                        TEXT_SOFT
                                                    },
                                                    false,
                                                );
                                                let name_galley = truncate_text_to_px(
                                                    ui.painter(),
                                                    proj_name,
                                                    if is_active {
                                                        theme::semibold(13.0)
                                                    } else {
                                                        egui::FontId::proportional(13.0)
                                                    },
                                                    if is_active || resp.hovered() {
                                                        TEXT
                                                    } else {
                                                        TEXT_SOFT
                                                    },
                                                    row_inner.width() - 56.0,
                                                );
                                                ui.painter().galley(
                                                    egui::pos2(
                                                        row_inner.left() + 30.0,
                                                        row_inner.center().y
                                                            - name_galley.size().y * 0.5,
                                                    ),
                                                    name_galley,
                                                    if is_active || resp.hovered() {
                                                        TEXT
                                                    } else {
                                                        TEXT_SOFT
                                                    },
                                                );
                                                if is_active {
                                                    theme::check(
                                                        ui.painter(),
                                                        egui::pos2(
                                                            row_inner.right() - 14.0,
                                                            row_inner.center().y,
                                                        ),
                                                        11.0,
                                                        TEXT,
                                                    );
                                                }
                                                if resp.clicked() {
                                                    selected_path_action =
                                                        Some(Some(proj_path.clone()));
                                                    close_menu = true;
                                                }
                                            }
                                        });
                                }
                                ProjectSubmenu::GitHub => {
                                    if !crate::github::is_configured(&self.github) {
                                        // Not connected -> show "Connexion"
                                        let (row_outer, resp) = ui.allocate_exact_size(
                                            egui::vec2(sub_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let resp = resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(self.tr(
                                                "Connect your GitHub account to access your public and private repositories",
                                                "Connecter votre compte GitHub pour accéder à vos dépôts publics et privés",
                                            ));
                                        let row_inner = row_outer.shrink2(egui::vec2(6.0, 2.0));
                                        if resp.hovered() {
                                            ui.painter().rect_filled(row_inner, 6.0, row_hover_bg);
                                        }
                                        let icon_rect = egui::Rect::from_center_size(
                                            egui::pos2(
                                                row_inner.left() + 14.0,
                                                row_inner.center().y,
                                            ),
                                            egui::vec2(15.0, 15.0),
                                        );
                                        theme::github_icon(
                                            ui.painter(),
                                            icon_rect,
                                            if resp.hovered() { TEXT } else { GOLD },
                                        );
                                        ui.painter().text(
                                            egui::pos2(
                                                row_inner.left() + 30.0,
                                                row_inner.center().y,
                                            ),
                                            egui::Align2::LEFT_CENTER,
                                            "Connexion",
                                            theme::semibold(13.0),
                                            if resp.hovered() { TEXT } else { GOLD },
                                        );
                                        if resp.clicked() {
                                            open_github_connect = true;
                                            close_menu = true;
                                        }
                                    } else {
                                        // Connected -> Search + all public & private repos sorted newest to oldest
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(sub_w, 30.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.add_space(12.0);
                                                let (icon_r, _) = ui.allocate_exact_size(
                                                    egui::vec2(14.0, 14.0),
                                                    egui::Sense::hover(),
                                                );
                                                theme::search(
                                                    ui.painter(),
                                                    icon_r.center(),
                                                    13.0,
                                                    MUTED,
                                                );
                                                ui.add_space(6.0);
                                                let te = egui::TextEdit::singleline(
                                                    &mut self.project_submenu_search,
                                                )
                                                .frame(egui::Frame::NONE)
                                                .desired_width(sub_w - 92.0)
                                                .font(egui::FontId::proportional(12.5))
                                                .hint_text(
                                                    egui::RichText::new("Search GitHub...")
                                                        .size(12.5)
                                                        .color(MUTED),
                                                );
                                                ui.add(te);
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new("↻")
                                                                .size(12.0)
                                                                .color(MUTED),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text(self.tr(
                                                        "Refresh GitHub repositories",
                                                        "Actualiser les dépôts GitHub",
                                                    ))
                                                    .clicked()
                                                {
                                                    refresh_github = true;
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new("⚙")
                                                                .size(12.0)
                                                                .color(MUTED),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text(self.tr(
                                                        "Change GitHub token / Enable private repos",
                                                        "Changer le token GitHub / Activer les dépôts privés",
                                                    ))
                                                    .clicked()
                                                {
                                                    open_github_connect = true;
                                                    close_menu = true;
                                                }
                                            },
                                        );
                                        ui.add_space(4.0);
                                        let sep_y = ui.cursor().top();
                                        ui.painter().hline(
                                            ui.max_rect().x_range(),
                                            sep_y,
                                            egui::Stroke::new(1.0, BORDER),
                                        );
                                        ui.add_space(4.0);

                                        if self.github_busy && self.github_remotes.is_empty() {
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.add_space(14.0);
                                                ui.add(
                                                    egui::Spinner::new().size(12.0).color(GOLD),
                                                );
                                                ui.label(
                                                    egui::RichText::new(self.tr(
                                                        "Loading GitHub projects…",
                                                        "Chargement des projets GitHub…",
                                                    ))
                                                    .size(12.0)
                                                    .color(MUTED),
                                                );
                                            });
                                            ui.add_space(8.0);
                                        } else {
                                            let total_count = self.github_remotes.len();
                                            let priv_count = self
                                                .github_remotes
                                                .iter()
                                                .filter(|r| r.private && !r.is_org)
                                                .count();
                                            let org_count = self
                                                .github_remotes
                                                .iter()
                                                .filter(|r| r.is_org)
                                                .count();
                                            let pub_count = self
                                                .github_remotes
                                                .iter()
                                                .filter(|r| !r.private && !r.is_org)
                                                .count();

                                            let org_accent =
                                                egui::Color32::from_rgb(168, 130, 255);
                                            let cur_filter = self.github_repo_filter;
                                            let mut next_filter = cur_filter;

                                            ui.allocate_ui_with_layout(
                                                egui::vec2(sub_w, 24.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add_space(8.0);
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let tabs: [(u8, String, egui::Color32); 4] = [
                                                        (
                                                            0,
                                                            format!(
                                                                "{} ({})",
                                                                self.tr("All", "Tous"),
                                                                total_count
                                                            ),
                                                            TEXT,
                                                        ),
                                                        (
                                                            1,
                                                            format!(
                                                                "{} ({})",
                                                                self.tr("Private", "Privé"),
                                                                priv_count
                                                            ),
                                                            GOLD,
                                                        ),
                                                        (
                                                            2,
                                                            format!("Org ({})", org_count),
                                                            org_accent,
                                                        ),
                                                        (
                                                            3,
                                                            format!("Public ({})", pub_count),
                                                            TEXT_SOFT,
                                                        ),
                                                    ];
                                                    for (id, label, accent) in tabs {
                                                        let selected = cur_filter == id;
                                                        let fill = if selected {
                                                            accent.gamma_multiply(0.18)
                                                        } else {
                                                            egui::Color32::from_white_alpha(6)
                                                        };
                                                        let stroke_col = if selected {
                                                            accent.gamma_multiply(0.65)
                                                        } else {
                                                            BORDER
                                                        };
                                                        let text_col = if selected {
                                                            accent
                                                        } else {
                                                            MUTED
                                                        };
                                                        let btn = egui::Button::new(
                                                            egui::RichText::new(label)
                                                                .size(10.5)
                                                                .color(text_col),
                                                        )
                                                        .fill(fill)
                                                        .stroke(egui::Stroke::new(1.0, stroke_col))
                                                        .corner_radius(5.0);
                                                        if ui.add(btn).clicked() {
                                                            next_filter = id;
                                                        }
                                                    }
                                                },
                                            );
                                            self.github_repo_filter = next_filter;
                                            ui.add_space(4.0);

                                            let sub_q =
                                                self.project_submenu_search.trim().to_lowercase();
                                            let active_filter = self.github_repo_filter;
                                            let filtered_repos: Vec<crate::github::RemoteRepo> =
                                                self.github_remotes
                                                    .iter()
                                                    .filter(|r| {
                                                        let matches_tab = match active_filter {
                                                            1 => r.private && !r.is_org,
                                                            2 => r.is_org,
                                                            3 => !r.private && !r.is_org,
                                                            _ => true,
                                                        };
                                                        matches_tab
                                                            && (sub_q.is_empty()
                                                                || r.full_name
                                                                    .to_lowercase()
                                                                    .contains(&sub_q))
                                                    })
                                                    .cloned()
                                                    .collect();

                                            egui::ScrollArea::vertical()
                                                .id_salt("github-projects-scroll")
                                                .max_height(260.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    ui.set_width(sub_w);
                                                    if filtered_repos.is_empty() {
                                                        ui.add_space(6.0);
                                                        ui.horizontal(|ui| {
                                                            ui.add_space(14.0);
                                                            ui.label(
                                                                egui::RichText::new(self.tr(
                                                                    "No repositories found",
                                                                    "Aucun dépôt trouvé",
                                                                ))
                                                                .size(12.0)
                                                                .color(DIM),
                                                            );
                                                        });
                                                        ui.add_space(6.0);
                                                    }
                                                    for repo in &filtered_repos {
                                                        let short_name = repo
                                                            .full_name
                                                            .split('/')
                                                            .next_back()
                                                            .unwrap_or(&repo.full_name);
                                                        let display_name = if repo.is_org
                                                            && !repo.owner.is_empty()
                                                        {
                                                            format!("{}/{}", repo.owner, short_name)
                                                        } else {
                                                            short_name.to_string()
                                                        };
                                                        let is_active = self
                                                            .selected_workspace
                                                            .as_ref()
                                                            .is_some_and(|w| {
                                                                w.name.eq_ignore_ascii_case(
                                                                    short_name,
                                                                ) || self
                                                                    .github
                                                                    .repos
                                                                    .iter()
                                                                    .any(|cfg| {
                                                                        cfg.local_path
                                                                            .eq_ignore_ascii_case(
                                                                                &w.path,
                                                                            )
                                                                            && cfg
                                                                                .full_name
                                                                                .eq_ignore_ascii_case(
                                                                                    &repo.full_name,
                                                                                )
                                                                    })
                                                            });
                                                        let (row_outer, resp) =
                                                            ui.allocate_exact_size(
                                                                egui::vec2(sub_w, 30.0),
                                                                egui::Sense::click(),
                                                            );
                                                        let hover_kind = if repo.is_org && repo.private {
                                                            format!(
                                                                "Organisation ({}) · Privé",
                                                                repo.owner
                                                            )
                                                        } else if repo.is_org {
                                                            format!(
                                                                "Organisation ({}) · Public",
                                                                repo.owner
                                                            )
                                                        } else if repo.private {
                                                            "Personnel · Privé".to_string()
                                                        } else {
                                                            "Personnel · Public".to_string()
                                                        };
                                                        let resp = resp
                                                            .on_hover_cursor(
                                                                egui::CursorIcon::PointingHand,
                                                            )
                                                            .on_hover_text(format!(
                                                                "{} — {}",
                                                                repo.full_name, hover_kind
                                                            ));
                                                        let row_inner = row_outer
                                                            .shrink2(egui::vec2(6.0, 1.0));
                                                        if resp.hovered() {
                                                            ui.painter().rect_filled(
                                                                row_inner,
                                                                6.0,
                                                                row_hover_bg,
                                                            );
                                                        }
                                                        let icon_rect =
                                                            egui::Rect::from_center_size(
                                                                egui::pos2(
                                                                    row_inner.left() + 14.0,
                                                                    row_inner.center().y,
                                                                ),
                                                                egui::vec2(15.0, 15.0),
                                                            );
                                                        let folder_col = if repo.is_org {
                                                            org_accent
                                                        } else if repo.private {
                                                            GOLD
                                                        } else if is_active || resp.hovered() {
                                                            TEXT
                                                        } else {
                                                            TEXT_SOFT
                                                        };
                                                        theme::folder(
                                                            ui.painter(),
                                                            icon_rect,
                                                            folder_col,
                                                            false,
                                                        );

                                                        // Badge configuration: clearly distinguish ORG vs PRIVÉ vs PUBLIC
                                                        let (badge_txt, badge_col, show_lock) =
                                                            if repo.is_org && repo.private {
                                                                ("ORG", org_accent, true)
                                                            } else if repo.is_org {
                                                                ("ORG", org_accent, false)
                                                            } else if repo.private {
                                                                ("PRIVÉ", GOLD, true)
                                                            } else {
                                                                ("PUBLIC", MUTED, false)
                                                            };

                                                        let badge_galley =
                                                            ui.painter().layout_no_wrap(
                                                                badge_txt.to_string(),
                                                                theme::semibold(9.5),
                                                                badge_col,
                                                            );
                                                        let lock_extra =
                                                            if show_lock { 13.0 } else { 0.0 };
                                                        let badge_w = badge_galley.size().x
                                                            + 10.0
                                                            + lock_extra;
                                                        let badge_h = 16.0;
                                                        let right_pad =
                                                            if is_active { 26.0 } else { 8.0 };
                                                        let badge_rect =
                                                            egui::Rect::from_min_size(
                                                                egui::pos2(
                                                                    row_inner.right()
                                                                        - right_pad
                                                                        - badge_w,
                                                                    row_inner.center().y
                                                                        - badge_h * 0.5,
                                                                ),
                                                                egui::vec2(badge_w, badge_h),
                                                            );
                                                        ui.painter().rect(
                                                            badge_rect,
                                                            4.0,
                                                            badge_col.gamma_multiply(0.14),
                                                            egui::Stroke::new(
                                                                1.0,
                                                                badge_col.gamma_multiply(0.45),
                                                            ),
                                                            egui::StrokeKind::Inside,
                                                        );
                                                        if show_lock {
                                                            let lock_r =
                                                                egui::Rect::from_center_size(
                                                                    egui::pos2(
                                                                        badge_rect.left() + 8.0,
                                                                        badge_rect.center().y,
                                                                    ),
                                                                    egui::vec2(9.5, 9.5),
                                                                );
                                                            theme::lock_icon(
                                                                ui.painter(),
                                                                lock_r,
                                                                badge_col,
                                                            );
                                                        }
                                                        ui.painter().galley(
                                                            egui::pos2(
                                                                badge_rect.left()
                                                                    + 5.0
                                                                    + lock_extra,
                                                                badge_rect.center().y
                                                                    - badge_galley.size().y * 0.5,
                                                            ),
                                                            badge_galley,
                                                            badge_col,
                                                        );

                                                        let right_reserved =
                                                            34.0 + badge_w + right_pad + 6.0;
                                                        let name_galley = truncate_text_to_px(
                                                            ui.painter(),
                                                            &display_name,
                                                            if is_active {
                                                                theme::semibold(12.5)
                                                            } else {
                                                                egui::FontId::proportional(12.5)
                                                            },
                                                            if is_active || resp.hovered() {
                                                                TEXT
                                                            } else {
                                                                TEXT_SOFT
                                                            },
                                                            (row_inner.width() - right_reserved)
                                                                .max(40.0),
                                                        );
                                                        ui.painter().galley(
                                                            egui::pos2(
                                                                row_inner.left() + 30.0,
                                                                row_inner.center().y
                                                                    - name_galley.size().y * 0.5,
                                                            ),
                                                            name_galley,
                                                            if is_active || resp.hovered() {
                                                                TEXT
                                                            } else {
                                                                TEXT_SOFT
                                                            },
                                                        );
                                                        if is_active {
                                                            theme::check(
                                                                ui.painter(),
                                                                egui::pos2(
                                                                    row_inner.right() - 12.0,
                                                                    row_inner.center().y,
                                                                ),
                                                                11.0,
                                                                TEXT,
                                                            );
                                                        }
                                                        if resp.clicked() {
                                                            clone_github_repo = Some(repo.clone());
                                                            close_menu = true;
                                                        }
                                                    }
                                                });
                                            ui.add_space(4.0);
                                            let sep_y2 = ui.cursor().top();
                                            ui.painter().hline(
                                                ui.max_rect().x_range(),
                                                sep_y2,
                                                egui::Stroke::new(1.0, BORDER),
                                            );
                                            ui.add_space(2.0);
                                            let (priv_outer, priv_resp) =
                                                ui.allocate_exact_size(
                                                    egui::vec2(sub_w, 32.0),
                                                    egui::Sense::click(),
                                                );
                                            let priv_resp = priv_resp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(self.tr(
                                                    "Configure personal & Organization GitHub API keys",
                                                    "Configurer vos clés API GitHub (Compte personnel & Organisation)",
                                                ));
                                            let priv_inner =
                                                priv_outer.shrink2(egui::vec2(6.0, 1.0));
                                            if priv_resp.hovered() {
                                                ui.painter().rect_filled(
                                                    priv_inner,
                                                    6.0,
                                                    row_hover_bg,
                                                );
                                            }
                                            let lock_r = egui::Rect::from_center_size(
                                                egui::pos2(
                                                    priv_inner.left() + 14.0,
                                                    priv_inner.center().y,
                                                ),
                                                egui::vec2(12.0, 12.0),
                                            );
                                            theme::lock_icon(ui.painter(), lock_r, GOLD);
                                            let footer_lbl = if !self.github.org_enabled
                                                || self.github.org_token.trim().is_empty()
                                            {
                                                self.tr(
                                                    "Private repos / Organization key…",
                                                    "Dépôts privés / Clé Organisation…",
                                                )
                                            } else {
                                                self.tr(
                                                    "GitHub & Organization keys…",
                                                    "Clés GitHub & Organisation…",
                                                )
                                            };
                                            ui.painter().text(
                                                egui::pos2(
                                                    priv_inner.left() + 28.0,
                                                    priv_inner.center().y,
                                                ),
                                                egui::Align2::LEFT_CENTER,
                                                footer_lbl,
                                                theme::semibold(12.0),
                                                GOLD,
                                            );
                                            if priv_resp.clicked() {
                                                open_github_connect = true;
                                                close_menu = true;
                                            }
                                        }
                                    }
                                }
                            }
                        });
                });
            sub_rect = Some(sub_area.response.rect);
        }

        if refresh_github {
            self.github_repos_fetched_once = false;
            self.ensure_github_repos_loaded(true);
        }
        if let Some(choice) = selected_path_action {
            self.select_project_workspace(choice);
        }
        if trigger_new_project {
            self.open_folder_picker(ctx, false);
        }
        if open_github_connect {
            self.github_token_input = self.github.token.clone();
            self.github_org_token_input = self.github.org_token.clone();
            self.github_connect_modal_open = true;
        }
        if let Some(repo) = clone_github_repo {
            self.select_or_clone_github_repo(repo);
        }

        // Click outside closes the project dropdown
        let clicked_outside = !self.project_menu_just_opened
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx.input(|i| {
                i.pointer.interact_pos().is_some_and(|pos| {
                    !main_rect.contains(pos) && !sub_rect.is_some_and(|sr| sr.contains(pos))
                })
            });
        self.project_menu_just_opened = false;

        if close_menu || clicked_outside {
            self.project_menu_open = None;
            self.project_submenu = None;
        }
    }

    pub(super) fn draw_github_connect_modal(&mut self, ctx: &egui::Context) {
        if !self.github_connect_modal_open {
            return;
        }
        let mut close = false;
        egui::Window::new(self.tr("Connect to GitHub", "Connexion à GitHub"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(14.0)
                    .inner_margin(24.0),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                if Self::dialog_header(ui, &self.tr("Connect to GitHub", "Connexion à GitHub")) {
                    close = true;
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "To see both PUBLIC and PRIVATE repositories, use a Classic Token with the 'repo' scope (pre-selected via the link below), or a Fine-Grained Token with 'All repositories' + 'Contents: Read & write'.",
                        "Pour afficher vos dépôts PUBLICS et PRIVÉS, utilisez un jeton classique avec la permission 'repo' (pré-cochée via le lien ci-dessous), ou un jeton fine-grained configuré sur « All repositories » + « Contents : Read & write ».",
                    ))
                    .size(12.5)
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
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "1. Personal API Key",
                        "1. Clé API (Compte personnel)",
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
                    ctx.open_url(egui::OpenUrl::new_tab(
                        "https://github.com/settings/tokens/new?scopes=repo&description=MashFlow-Private-Repos",
                    ));
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                let org_cb_label = self.tr(
                    "Include a GitHub Organization (2nd API key)",
                    "Inclure une Organisation GitHub (2e clé API)",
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
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://github.com/settings/personal-access-tokens/new",
                        ));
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
                        ctx.open_url(egui::OpenUrl::new_tab(
                            "https://github.com/settings/tokens/new?scopes=repo,read:org&description=MashFlow-Organization",
                        ));
                    }
                }

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if Self::gold_button(ui, &self.tr("Connect", "Connexion")) {
                        let token = self.github_token_input.trim().to_string();
                        let org_token = self.github_org_token_input.trim().to_string();
                        let has_primary = !token.is_empty();
                        let has_org = self.github.org_enabled && !org_token.is_empty();
                        if !has_primary && !has_org {
                            self.toast(
                                self.tr("Please paste a GitHub token.", "Veuillez coller au moins une clé API GitHub."),
                                true,
                            );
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
        if close {
            self.github_connect_modal_open = false;
        }
    }

    pub(super) fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else { return };
        let elapsed = toast.created.elapsed().as_secs_f32();
        if elapsed > 4.0 {
            self.toast = None;
            return;
        }
        let enter_t = theme::ease_out_cubic((elapsed / 0.22).clamp(0.0, 1.0));
        let exit_t = if elapsed > 3.74 {
            theme::ease_out_cubic(((4.0 - elapsed) / 0.26).clamp(0.0, 1.0))
        } else {
            1.0
        };
        let t = enter_t.min(exit_t);
        let y_off = -24.0 + 40.0 * t;
        let color = if toast.error { RED } else { GREEN };
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, y_off])
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(SURFACE_RAISED)
                    .stroke(egui::Stroke::new(1.0, color))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(&toast.text).size(13.0).color(TEXT));
                    });
            });
        if elapsed < 0.24 || elapsed > 3.70 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
}
