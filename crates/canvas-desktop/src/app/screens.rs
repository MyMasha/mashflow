use super::*;

impl DesktopApp {
    pub(super) fn refresh_automations(&mut self) {
        self.automations = store::list_automations();
    }

    pub(super) fn page_header(&mut self, ui: &mut egui::Ui, title: &str) -> egui::Rect {
        let rect = ui.max_rect();
        let header = egui::Rect::from_min_size(rect.left_top(), egui::vec2(rect.width(), 48.0));
        let back_rect = egui::Rect::from_center_size(
            egui::pos2(header.left() + 22.0, header.center().y),
            egui::vec2(28.0, 28.0),
        );
        let back_resp = ui.interact(back_rect, egui::Id::new(("page-back", title)), egui::Sense::click());
        if back_resp.hovered() {
            ui.painter().rect_filled(back_rect, 6.0, SURFACE_RAISED);
        }
        theme::back_arrow(
            ui.painter(),
            back_rect.center(),
            16.0,
            if back_resp.hovered() { TEXT } else { MUTED },
        );
        if back_resp.clicked() {
            if !self.nav_back.is_empty() {
                self.go_back();
            } else {
                self.navigate_to(Screen::Home);
            }
        }
        ui.painter().text(
            egui::pos2(header.left() + 48.0, header.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(15.0),
            TEXT,
        );
        ui.painter().hline(header.x_range(), header.bottom(), egui::Stroke::new(1.0, BORDER));
        egui::Rect::from_min_max(egui::pos2(rect.left(), header.bottom()), rect.right_bottom())
    }

    pub(super) fn page_body<'a>(&self, ui: &'a mut egui::Ui, body: egui::Rect) -> egui::Ui {
        ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        )
    }

    pub(super) fn draw_screen_back_button(&mut self, ui: &mut egui::Ui, id: &str) {
        let label = self.tr("Back", "Retour");
        let font = theme::semibold(12.0);
        let text_w = ui
            .painter()
            .layout_no_wrap(label.clone(), font.clone(), TEXT)
            .size()
            .x;
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2((text_w + 34.0).max(76.0), 28.0),
            egui::Sense::click(),
        );
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Return to previous screen", "Revenir à l'écran précédent"));
        let bg = if resp.hovered() {
            SURFACE_RAISED
        } else {
            egui::Color32::from_rgb(0x1C, 0x1C, 0x1A)
        };
        let stroke = if resp.hovered() { BORDER_STRONG } else { BORDER };
        let fg = if resp.hovered() { TEXT } else { TEXT_SOFT };
        ui.painter().rect_filled(rect, 7.0, bg);
        ui.painter().rect_stroke(
            rect,
            7.0,
            egui::Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        theme::back_arrow(
            ui.painter(),
            egui::pos2(rect.left() + 14.0, rect.center().y),
            12.0,
            fg,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
        let _ = id;
        if resp.clicked() {
            if !self.nav_back.is_empty() {
                self.go_back();
            } else {
                self.navigate_to(Screen::Home);
            }
        }
    }

    pub(super) fn draw_history(&mut self, ui: &mut egui::Ui) {
        let mut open_id: Option<String> = None;
        let mut delete_item: Option<(String, String)> = None;

        egui::ScrollArea::vertical()
            .id_salt("history-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 96.0).clamp(360.0, 920.0);
                let left_pad = ((avail_w - content_w) * 0.5).max(24.0);

                ui.add_space(54.0);
                ui.horizontal(|ui| {
                    ui.add_space(left_pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);

                        // Header row: Back + "Projets & conversations" + "+ Ouvrir un dossier"
                        ui.horizontal(|ui| {
                            self.draw_screen_back_button(ui, "history-back");
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Projects & conversations",
                                    "Projets & conversations",
                                ))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let btn = egui::Button::new(
                                        egui::RichText::new(self.tr(
                                            "+ Open folder…",
                                            "+ Ouvrir un dossier…",
                                        ))
                                        .font(theme::semibold(12.0))
                                        .color(egui::Color32::from_rgb(0x14, 0x14, 0x13)),
                                    )
                                    .fill(GOLD)
                                    .corner_radius(7.0);
                                    if ui.add(btn).clicked() {
                                        let ctx_clone = ui.ctx().clone();
                                        self.open_folder_picker(
                                            &ctx_clone,
                                            FolderPickTarget::Workspace,
                                        );
                                    }
                                },
                            );
                        });

                        ui.add_space(18.0);

                        // Search bar (height 40, rx 8, fill #1C1C1A, stroke #282825)
                        let (search_rect, _) = ui.allocate_exact_size(
                            egui::vec2(content_w, 40.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            search_rect,
                            8.0,
                            egui::Color32::from_rgb(0x1C, 0x1C, 0x1A),
                        );
                        ui.painter().rect_stroke(
                            search_rect,
                            8.0,
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x28, 0x28, 0x25)),
                            egui::StrokeKind::Inside,
                        );
                        let has_query = !self.history_query.is_empty();
                        let clear_reserve = if has_query { 34.0 } else { 0.0 };
                        let mut search_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(egui::Rect::from_min_max(
                                    egui::pos2(search_rect.left() + 14.0, search_rect.top() + 8.0),
                                    egui::pos2(
                                        search_rect.right() - 14.0 - clear_reserve,
                                        search_rect.bottom() - 8.0,
                                    ),
                                ))
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        let search_hint = self.tr(
                            "Search a conversation or repository…",
                            "Rechercher une conversation ou un dépôt…",
                        );
                        search_ui.add(
                            egui::TextEdit::singleline(&mut self.history_query)
                                .frame(egui::Frame::NONE)
                                .desired_width((content_w - 32.0 - clear_reserve).max(120.0))
                                .font(egui::FontId::proportional(13.0))
                                .text_color(TEXT)
                                .hint_text(
                                    egui::RichText::new(search_hint)
                                        .size(13.0)
                                        .color(DIM),
                                ),
                        );
                        if has_query {
                            let clear_rect = egui::Rect::from_center_size(
                                egui::pos2(search_rect.right() - 20.0, search_rect.center().y),
                                egui::vec2(28.0, 28.0),
                            );
                            let clear_resp = ui
                                .interact(
                                    clear_rect,
                                    egui::Id::new("history-search-clear"),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(self.tr("Clear search", "Effacer la recherche"));
                            if clear_resp.hovered() {
                                ui.painter().rect_filled(clear_rect, 6.0, SURFACE_RAISED);
                            }
                            theme::x(
                                ui.painter(),
                                clear_rect.center(),
                                8.0,
                                if clear_resp.hovered() { TEXT } else { MUTED },
                            );
                            if clear_resp.clicked() {
                                self.history_query.clear();
                            }
                        }

                        ui.add_space(28.0);

                        // Section label: "Aujourd'hui" / "Conversations"
                        ui.label(
                            egui::RichText::new(self.tr("Recent", "Aujourd'hui"))
                                .font(theme::semibold(11.5))
                                .color(DIM),
                        );
                        ui.add_space(8.0);
                        let sep_y = ui.cursor().top();
                        let col_left = ui.cursor().left();
                        ui.painter().hline(
                            col_left..=(col_left + content_w),
                            sep_y,
                            egui::Stroke::new(1.0, BORDER),
                        );

                        let filtered = self.filtered_history_conversations();

                        if filtered.is_empty() {
                            ui.add_space(24.0);
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "No conversations yet.",
                                    "Aucune conversation trouvée.",
                                ))
                                .size(13.0)
                                .color(MUTED),
                            );
                        }

                        for conv in filtered {
                            let proj_label = conv
                                .normalized_workspace()
                                .map(|w| crate::model::workspace_label(&w))
                                .unwrap_or_else(|| "Sandbox".to_string());
                            let rel = relative_time(&conv.updated_at);

                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                egui::vec2(content_w, 54.0),
                                egui::Sense::click(),
                            );
                            let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let del_rect = egui::Rect::from_center_size(
                                egui::pos2(row_rect.right() - 16.0, row_rect.center().y),
                                egui::vec2(28.0, 28.0),
                            );
                            let del_resp = ui
                                .interact(
                                    del_rect,
                                    egui::Id::new(("hist-del", conv.id.as_str())),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);

                            if row_resp.hovered() || del_resp.hovered() {
                                ui.painter().rect_filled(
                                    row_rect,
                                    6.0,
                                    egui::Color32::from_rgb(0x18, 0x18, 0x16),
                                );
                            }

                            let cleaned_title = crate::model::clean_display_title(&conv.title);
                            let title_txt = if cleaned_title.trim().is_empty() {
                                self.tr("Untitled", "Sans titre")
                            } else {
                                cleaned_title
                            };
                            let ws_x =
                                (row_rect.left() + content_w * 0.72).max(row_rect.left() + 260.0);
                            let title_rect = egui::Rect::from_min_max(
                                egui::pos2(row_rect.left() + 6.0, row_rect.top() + 8.0),
                                egui::pos2(ws_x - 16.0, row_rect.bottom() - 8.0),
                            );
                            self.draw_truncated(ui, title_rect, &title_txt, 13.5, TEXT);

                            let ws_rect = egui::Rect::from_min_max(
                                egui::pos2(ws_x, row_rect.top() + 8.0),
                                egui::pos2(row_rect.right() - 84.0, row_rect.bottom() - 8.0),
                            );
                            self.draw_truncated(ui, ws_rect, &proj_label, 12.5, DIM);

                            let time_right = if row_resp.hovered() || del_resp.hovered() {
                                row_rect.right() - 36.0
                            } else {
                                row_rect.right() - 6.0
                            };
                            ui.painter().text(
                                egui::pos2(time_right, row_rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                rel,
                                egui::FontId::proportional(12.5),
                                DIM,
                            );

                            if row_resp.hovered() || del_resp.hovered() {
                                theme::x(
                                    ui.painter(),
                                    del_rect.center(),
                                    7.5,
                                    if del_resp.hovered() { RED } else { MUTED },
                                );
                            }

                            ui.painter().hline(
                                row_rect.x_range(),
                                row_rect.bottom(),
                                egui::Stroke::new(1.0, egui::Color32::from_rgb(0x1E, 0x1E, 0x1C)),
                            );

                            if del_resp.clicked() {
                                delete_item = Some((conv.id.clone(), conv.title.clone()));
                            } else if row_resp.clicked() {
                                open_id = Some(conv.id.clone());
                            }
                        }
                        ui.add_space(32.0);
                    });
                });
            });

        if let Some(id) = open_id {
            self.show_conversation(id);
        }
        if let Some((id, title)) = delete_item {
            self.confirm = Some(ConfirmKind::Delete { id, title });
        }
    }

    fn draw_two_line_text(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        text: &str,
        font_size: f32,
        color: egui::Color32,
    ) {
        if rect.width() <= 4.0 || rect.height() <= 4.0 {
            return;
        }
        let mut job = egui::text::LayoutJob::simple(
            text.to_string(),
            egui::FontId::proportional(font_size),
            color,
            rect.width(),
        );
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        job.wrap.overflow_character = Some('…');
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter()
            .with_clip_rect(rect)
            .galley(rect.left_top(), galley, color);
    }

    fn draw_extension_icon_badge(
        painter: &egui::Painter,
        rect: egui::Rect,
        name: &str,
        source: &str,
        accent: egui::Color32,
    ) {
        painter.rect_filled(rect, 8.0, accent.gamma_multiply(0.14));
        painter.rect_stroke(
            rect,
            8.0,
            egui::Stroke::new(1.0, accent.gamma_multiply(0.32)),
            egui::StrokeKind::Inside,
        );
        let lower = name.to_ascii_lowercase();
        let c = rect.center();
        if source == "claude" {
            theme::provider_icon(painter, "claude", c, 15.0, accent);
        } else if source == "gemini" {
            theme::provider_icon(painter, "gemini", c, 15.0, accent);
        } else if source == "codex" {
            theme::provider_icon(painter, "chatgpt", c, 15.0, accent);
        } else if lower.contains("github") {
            theme::github_icon(
                painter,
                egui::Rect::from_center_size(c, egui::vec2(15.0, 15.0)),
                accent,
            );
        } else if lower.contains("git")
            || lower.contains("branch")
            || lower.contains("commit")
            || lower.contains("pr")
        {
            theme::git_branch_icon(
                painter,
                egui::Rect::from_center_size(c, egui::vec2(14.0, 14.0)),
                accent,
            );
        } else if lower.contains("sec")
            || lower.contains("audit")
            || lower.contains("auth")
            || lower.contains("vuln")
            || lower.contains("guard")
        {
            theme::shield_icon(painter, c, 14.0, accent);
        } else if lower.contains("bash")
            || lower.contains("shell")
            || lower.contains("cli")
            || lower.contains("term")
            || lower.contains("cmd")
            || lower.contains("test")
            || lower.contains("exec")
        {
            theme::terminal_icon(painter, c, 14.0, accent);
        } else if lower.contains("doc")
            || lower.contains("pdf")
            || lower.contains("xlsx")
            || lower.contains("pptx")
            || lower.contains("read")
            || lower.contains("write")
            || lower.contains("file")
        {
            theme::doc_icon(painter, c, 14.0, accent);
        } else if lower.contains("ui")
            || lower.contains("web")
            || lower.contains("design")
            || lower.contains("art")
            || lower.contains("front")
            || lower.contains("css")
            || lower.contains("react")
            || lower.contains("canvas")
        {
            theme::layers_icon(painter, c, 14.0, accent);
        } else {
            theme::toolbox_icon(painter, c, 14.0, accent);
        }
    }

    pub(super) fn draw_customize(&mut self, ui: &mut egui::Ui) {
        let mut tool_toggles: Vec<(String, bool)> = Vec::new();
        let mut skill_toggles: Vec<(String, bool)> = Vec::new();
        let mut plugin_toggles: Vec<(String, bool)> = Vec::new();
        let mut github_plugin_toggle: Option<bool> = None;
        let mut delete_skill: Option<String> = None;
        let active_ws_for_skills = self
            .current_conversation()
            .and_then(|c| c.normalized_workspace())
            .or_else(|| self.selected_workspace.as_ref().map(|w| w.path.clone()))
            .map(std::path::PathBuf::from);

        let all_skills = crate::skills::load_dynamic(
            active_ws_for_skills.as_deref(),
            &self.extra_folders,
            &[],
            &self.prefs.disabled_plugins,
        );
        let tools_defs = crate::tools::definitions();
        let mut mcp_config = self.cached_mcp_config();
        let mut mcp_changed = false;
        let plugins_list = self.cached_installed_plugins();
        let extensions_list = self.cached_installed_extensions();
        let total_plugins = 1 + plugins_list.len() + extensions_list.len();

        let tab_id = egui::Id::new("customize-active-tab");
        let filter_id = egui::Id::new("customize-skill-filter");
        let gh_open_id = egui::Id::new("customize-gh-open");
        let search_id = egui::Id::new("customize-search-query");

        let mut active_tab: usize = ui
            .ctx()
            .data_mut(|d| d.get_temp::<usize>(tab_id).unwrap_or(0));
        let mut skill_filter: u8 = ui
            .ctx()
            .data_mut(|d| d.get_temp::<u8>(filter_id).unwrap_or(0));
        let mut gh_import_open: bool = ui
            .ctx()
            .data_mut(|d| d.get_temp::<bool>(gh_open_id).unwrap_or(false));
        let mut search_query: String = ui
            .ctx()
            .data_mut(|d| d.get_temp::<String>(search_id).unwrap_or_default());

        let box_bg = egui::Color32::from_rgb(0x1C, 0x1C, 0x1A);
        let box_border = egui::Color32::from_rgb(0x2A, 0x2A, 0x27);
        let card_bg = egui::Color32::from_rgb(0x18, 0x18, 0x16);
        let card_bg_hov = egui::Color32::from_rgb(0x1F, 0x1F, 0x1C);
        let card_border = egui::Color32::from_rgb(0x25, 0x25, 0x22);

        egui::ScrollArea::vertical()
            .id_salt("customize-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 84.0).clamp(460.0, 1220.0);
                let left_pad = ((avail_w - content_w) * 0.5).max(24.0);
                let grid_cols: usize = if content_w >= 960.0 {
                    3
                } else if content_w >= 580.0 {
                    2
                } else {
                    1
                };
                let grid_gap = 12.0;
                let col_w = ((content_w - grid_gap * (grid_cols as f32 - 1.0))
                    / grid_cols as f32)
                    .floor();

                ui.add_space(46.0);
                ui.horizontal(|ui| {
                    ui.add_space(left_pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);

                        // ── Header: Back + Title + Subtitle on left, Action buttons on right ──
                        ui.horizontal(|ui| {
                            self.draw_screen_back_button(ui, "customize-back");
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(self.tr("Extensions", "Extensions"))
                                        .font(theme::semibold(21.0))
                                        .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Manage agent skills, MCP tool servers, native tools, and plugins.",
                                        "Compétences (Skills), serveurs MCP, outils natifs et plugins de l'agent.",
                                    ))
                                    .size(13.0)
                                    .color(MUTED),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;

                                    // Primary CTA: "+ Créer un skill"
                                    let create_label = self.tr("+ New skill", "+ Créer un skill");
                                    let create_font = theme::semibold(12.0);
                                    let create_gal = ui.painter().layout_no_wrap(
                                        create_label.clone(),
                                        create_font.clone(),
                                        egui::Color32::from_rgb(0x14, 0x14, 0x13),
                                    );
                                    let (c_rect, c_resp) = ui.allocate_exact_size(
                                        egui::vec2(create_gal.size().x + 24.0, 32.0),
                                        egui::Sense::click(),
                                    );
                                    let c_resp =
                                        c_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        c_rect,
                                        7.0,
                                        if c_resp.hovered() {
                                            GOLD.gamma_multiply(1.08)
                                        } else {
                                            GOLD
                                        },
                                    );
                                    ui.painter().text(
                                        c_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        &create_label,
                                        create_font,
                                        egui::Color32::from_rgb(0x14, 0x14, 0x13),
                                    );
                                    if c_resp.clicked() {
                                        active_tab = 0;
                                        self.skill_dialog_open = !self.skill_dialog_open;
                                    }

                                    // Secondary CTA: "Importer GitHub"
                                    let gh_label = self.tr("Import GitHub", "Importer GitHub");
                                    let gh_font = egui::FontId::proportional(12.0);
                                    let gh_gal = ui.painter().layout_no_wrap(
                                        gh_label.clone(),
                                        gh_font.clone(),
                                        TEXT_SOFT,
                                    );
                                    let (gh_rect, gh_resp) = ui.allocate_exact_size(
                                        egui::vec2(gh_gal.size().x + 36.0, 32.0),
                                        egui::Sense::click(),
                                    );
                                    let gh_resp =
                                        gh_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        gh_rect,
                                        7.0,
                                        if gh_import_open || gh_resp.hovered() {
                                            egui::Color32::from_rgb(0x23, 0x22, 0x1F)
                                        } else {
                                            box_bg
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        gh_rect,
                                        7.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if gh_import_open || gh_resp.hovered() {
                                                GOLD
                                            } else {
                                                box_border
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::github_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(gh_rect.left() + 15.0, gh_rect.center().y),
                                            egui::vec2(12.5, 12.5),
                                        ),
                                        if gh_import_open || gh_resp.hovered() {
                                            GOLD
                                        } else {
                                            MUTED
                                        },
                                    );
                                    ui.painter().text(
                                        egui::pos2(gh_rect.left() + 27.0, gh_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &gh_label,
                                        gh_font,
                                        if gh_import_open || gh_resp.hovered() {
                                            TEXT
                                        } else {
                                            TEXT_SOFT
                                        },
                                    );
                                    if gh_resp.clicked() {
                                        active_tab = 0;
                                        gh_import_open = !gh_import_open;
                                    }

                                    // Secondary CTA: "Importer dossier…"
                                    let imp_label = self.tr("Import folder…", "Importer dossier…");
                                    let imp_font = egui::FontId::proportional(12.0);
                                    let imp_gal = ui.painter().layout_no_wrap(
                                        imp_label.clone(),
                                        imp_font.clone(),
                                        TEXT_SOFT,
                                    );
                                    let (imp_rect, imp_resp) = ui.allocate_exact_size(
                                        egui::vec2(imp_gal.size().x + 38.0, 32.0),
                                        egui::Sense::click(),
                                    );
                                    let imp_resp =
                                        imp_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        imp_rect,
                                        7.0,
                                        if imp_resp.hovered() {
                                            egui::Color32::from_rgb(0x22, 0x22, 0x20)
                                        } else {
                                            box_bg
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        imp_rect,
                                        7.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if imp_resp.hovered() { GOLD } else { box_border },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::folder(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(imp_rect.left() + 15.0, imp_rect.center().y),
                                            egui::vec2(12.0, 12.0),
                                        ),
                                        if imp_resp.hovered() { TEXT } else { MUTED },
                                        false,
                                    );
                                    ui.painter().text(
                                        egui::pos2(imp_rect.left() + 27.0, imp_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &imp_label,
                                        imp_font,
                                        if imp_resp.hovered() { TEXT } else { TEXT_SOFT },
                                    );
                                    if imp_resp.clicked() {
                                        let title = self.tr(
                                            "Choose a skills folder to import",
                                            "Choisir un dossier de skills à importer",
                                        );
                                        let tx = self.tx.clone();
                                        let ctx = self.ctx.clone();
                                        std::thread::spawn(move || {
                                            if let Some(folder) =
                                                crate::folder_picker::pick_folder_blocking(title)
                                            {
                                                let res = crate::skills::import_from_local_path(
                                                    std::path::Path::new(&folder),
                                                );
                                                deliver(&tx, &ctx, Msg::SkillImported(res));
                                            }
                                        });
                                    }
                                },
                            );
                        });

                        ui.add_space(22.0);

                        // ── Horizontal Underline Tabs (matching Paramètres) ──
                        let tabs = [
                            (0usize, format!("Skills ({})", all_skills.len())),
                            (
                                1usize,
                                format!(
                                    "{} ({})",
                                    self.tr("MCP Servers", "Serveurs MCP"),
                                    mcp_config.servers.len()
                                ),
                            ),
                            (
                                2usize,
                                format!(
                                    "{} ({})",
                                    self.tr("Native Tools", "Outils natifs"),
                                    tools_defs.len()
                                ),
                            ),
                            (3usize, format!("Plugins ({total_plugins})")),
                        ];
                        let (tabs_rect, _) = ui.allocate_exact_size(
                            egui::vec2(content_w, 30.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().hline(
                            tabs_rect.x_range(),
                            tabs_rect.bottom(),
                            egui::Stroke::new(1.0, BORDER),
                        );

                        let mut tab_x = tabs_rect.left();
                        let mut active_u_x = tabs_rect.left();
                        let mut active_u_w = 64.0;
                        for (idx, label) in tabs {
                            let active = active_tab == idx;
                            let font = if active {
                                theme::semibold(13.0)
                            } else {
                                egui::FontId::proportional(13.0)
                            };
                            let galley = ui.painter().layout_no_wrap(
                                label.clone(),
                                font.clone(),
                                if active { TEXT } else { MUTED },
                            );
                            let tab_w = galley.size().x + 4.0;
                            let item_rect = egui::Rect::from_min_max(
                                egui::pos2(tab_x, tabs_rect.top()),
                                egui::pos2(tab_x + tab_w, tabs_rect.bottom()),
                            );
                            let resp = ui
                                .interact(
                                    item_rect.expand2(egui::vec2(6.0, 2.0)),
                                    egui::Id::new(("customize-tab", idx)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let col = if active || resp.hovered() { TEXT } else { MUTED };
                            ui.painter().text(
                                egui::pos2(tab_x, tabs_rect.top() + 10.0),
                                egui::Align2::LEFT_CENTER,
                                &label,
                                font,
                                col,
                            );
                            if active {
                                active_u_x = tab_x;
                                active_u_w = galley.size().x;
                            }
                            if resp.clicked() {
                                active_tab = idx;
                            }
                            tab_x += tab_w + 28.0;
                        }
                        let anim_u_x = ui.ctx().animate_value_with_time(
                            egui::Id::new("customize-tab-u-x"),
                            active_u_x,
                            0.18,
                        );
                        let anim_u_w = ui.ctx().animate_value_with_time(
                            egui::Id::new("customize-tab-u-w"),
                            active_u_w,
                            0.18,
                        );
                        ui.painter().hline(
                            anim_u_x..=(anim_u_x + anim_u_w),
                            tabs_rect.bottom() - 1.0,
                            egui::Stroke::new(2.0, GOLD),
                        );

                        ui.add_space(18.0);

                        match active_tab {
                            0 => {
                                // ── Optional Collapsible GitHub Import Drawer ──
                                if gh_import_open || self.importing_skill {
                                    egui::Frame::NONE
                                        .fill(card_bg)
                                        .stroke(egui::Stroke::new(1.0, box_border))
                                        .corner_radius(10.0)
                                        .inner_margin(14.0)
                                        .show(ui, |ui| {
                                            ui.set_min_width(content_w - 28.0);
                                            ui.set_max_width(content_w - 28.0);
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Import from GitHub URL (Repository, subfolder or SKILL.md / CLAUDE.md / AGENTS.md)",
                                                    "Importer depuis un lien GitHub (Dépôt, sous-dossier ou SKILL.md / CLAUDE.md / AGENTS.md)",
                                                ))
                                                .font(theme::semibold(12.5))
                                                .color(TEXT),
                                            );
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                let input_w =
                                                    (ui.available_width() - 150.0).max(160.0);
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.skill_github_url,
                                                    )
                                                    .desired_width(input_w)
                                                    .hint_text(
                                                        "https://github.com/anthropics/skills",
                                                    ),
                                                );
                                                let enter_pressed = resp.lost_focus()
                                                    && ui.input(|i| {
                                                        i.key_pressed(egui::Key::Enter)
                                                    });
                                                let btn_label = if self.importing_skill {
                                                    self.tr("Importing…", "Importation…")
                                                } else {
                                                    self.tr("Import GitHub", "Importer")
                                                };
                                                let btn = ui.add_enabled(
                                                    !self.importing_skill
                                                        && !self
                                                            .skill_github_url
                                                            .trim()
                                                            .is_empty(),
                                                    egui::Button::new(
                                                        egui::RichText::new(btn_label)
                                                            .font(theme::semibold(12.0))
                                                            .color(BASE),
                                                    )
                                                    .fill(GOLD)
                                                    .corner_radius(6.0),
                                                );
                                                if (btn.clicked() || enter_pressed)
                                                    && !self.importing_skill
                                                    && !self.skill_github_url.trim().is_empty()
                                                {
                                                    self.importing_skill = true;
                                                    let url =
                                                        self.skill_github_url.trim().to_string();
                                                    let tx = self.tx.clone();
                                                    let ctx = self.ctx.clone();
                                                    std::thread::spawn(move || {
                                                        let res =
                                                            crate::skills::import_from_github(
                                                                &url,
                                                            );
                                                        deliver(
                                                            &tx,
                                                            &ctx,
                                                            Msg::SkillImported(res),
                                                        );
                                                    });
                                                }
                                            });
                                            ui.add_space(8.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                ui.label(
                                                    egui::RichText::new(self.tr(
                                                        "Quick packs:",
                                                        "Packs rapides :",
                                                    ))
                                                    .size(11.5)
                                                    .color(DIM),
                                                );
                                                for (pack_label, pack_url) in [
                                                    (
                                                        "+ Anthropic Official Skills",
                                                        "https://github.com/anthropics/skills",
                                                    ),
                                                    (
                                                        "+ Co-op Anything (14 Skills + MCP)",
                                                        "https://github.com/cranebeaker/coop-anything",
                                                    ),
                                                ] {
                                                    let pack_btn = ui.add_enabled(
                                                        !self.importing_skill,
                                                        egui::Button::new(
                                                            egui::RichText::new(pack_label)
                                                                .size(11.5)
                                                                .color(GOLD),
                                                        )
                                                        .fill(box_bg)
                                                        .stroke(egui::Stroke::new(1.0, box_border))
                                                        .corner_radius(6.0),
                                                    );
                                                    if pack_btn.clicked() && !self.importing_skill {
                                                        self.skill_github_url =
                                                            pack_url.to_string();
                                                        self.importing_skill = true;
                                                        let url = pack_url.to_string();
                                                        let tx = self.tx.clone();
                                                        let ctx = self.ctx.clone();
                                                        std::thread::spawn(move || {
                                                            let res =
                                                                crate::skills::import_from_github(
                                                                    &url,
                                                                );
                                                            deliver(
                                                                &tx,
                                                                &ctx,
                                                                Msg::SkillImported(res),
                                                            );
                                                        });
                                                    }
                                                }
                                            });
                                        });
                                    ui.add_space(12.0);
                                }

                                // ── Optional Collapsible Create Skill Drawer ──
                                if self.skill_dialog_open {
                                    egui::Frame::NONE
                                        .fill(card_bg)
                                        .stroke(egui::Stroke::new(1.0, box_border))
                                        .corner_radius(10.0)
                                        .inner_margin(14.0)
                                        .show(ui, |ui| {
                                            ui.set_min_width(content_w - 28.0);
                                            ui.set_max_width(content_w - 28.0);
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Create a custom skill",
                                                    "Nouvelle compétence personnalisée",
                                                ))
                                                .font(theme::semibold(13.5))
                                                .color(TEXT),
                                            );
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                let half_w = (content_w - 42.0) * 0.38;
                                                let desc_w = (content_w - 42.0) * 0.62;
                                                let hint_name = self.tr(
                                                    "Name (e.g. security-review)",
                                                    "Nom (ex: audit-securite)",
                                                );
                                                let hint_desc = self.tr(
                                                    "Short description of when to use it…",
                                                    "Description courte d'utilisation…",
                                                );
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.new_skill_name,
                                                    )
                                                    .desired_width(half_w)
                                                    .hint_text(hint_name),
                                                );
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.new_skill_desc,
                                                    )
                                                    .desired_width(desc_w)
                                                    .hint_text(hint_desc),
                                                );
                                            });
                                            ui.add_space(8.0);
                                            ui.add(
                                                egui::TextEdit::multiline(&mut self.new_skill_body)
                                                    .desired_rows(4)
                                                    .desired_width(f32::INFINITY)
                                                    .hint_text(
                                                        "# Instructions\n1. Inspecter...\n2. Vérifier...",
                                                    ),
                                            );
                                            ui.add_space(10.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                if Self::gold_button(
                                                    ui,
                                                    &self.tr("Save skill", "Enregistrer"),
                                                ) {
                                                    match crate::skills::save_user_skill(
                                                        &self.new_skill_name,
                                                        &self.new_skill_desc,
                                                        &self.new_skill_body,
                                                    ) {
                                                        Ok(_) => {
                                                            self.new_skill_name.clear();
                                                            self.new_skill_desc.clear();
                                                            self.new_skill_body.clear();
                                                            self.skill_dialog_open = false;
                                                            self.toast(
                                                                self.tr(
                                                                    "Skill saved.",
                                                                    "Compétence enregistrée.",
                                                                ),
                                                                false,
                                                            );
                                                        }
                                                        Err(err) => self.toast(err, true),
                                                    }
                                                }
                                                if ui
                                                    .button(self.tr("Cancel", "Annuler"))
                                                    .clicked()
                                                {
                                                    self.skill_dialog_open = false;
                                                }
                                            });
                                        });
                                    ui.add_space(12.0);
                                }

                                // ── Search Bar + Filter Pills (Tous | Perso | Intégrés | Actifs) ──
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let filter_bar_w = 290.0f32.min(content_w * 0.44);
                                    let search_w = (content_w - filter_bar_w - 8.0).max(180.0);
                                    let (s_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(search_w, 36.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(s_rect, 8.0, box_bg);
                                    ui.painter().rect_stroke(
                                        s_rect,
                                        8.0,
                                        egui::Stroke::new(1.0, box_border),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::search(
                                        ui.painter(),
                                        egui::pos2(s_rect.left() + 16.0, s_rect.center().y),
                                        13.0,
                                        MUTED,
                                    );
                                    let hint_search = self.tr(
                                        "Search a skill by name, source or description…",
                                        "Rechercher un skill par nom, source ou description…",
                                    );
                                    let mut s_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(egui::Rect::from_min_max(
                                                egui::pos2(s_rect.left() + 32.0, s_rect.top() + 6.0),
                                                egui::pos2(s_rect.right() - 10.0, s_rect.bottom() - 6.0),
                                            ))
                                            .layout(egui::Layout::left_to_right(
                                                egui::Align::Center,
                                            )),
                                    );
                                    s_ui.add(
                                        egui::TextEdit::singleline(&mut search_query)
                                            .frame(egui::Frame::NONE)
                                            .desired_width(search_w - 44.0)
                                            .font(egui::FontId::proportional(12.5))
                                            .text_color(TEXT)
                                            .hint_text(
                                                egui::RichText::new(hint_search)
                                                    .size(12.5)
                                                    .color(DIM),
                                            ),
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            let (open_dir_r, open_dir_resp) = ui
                                                .allocate_exact_size(
                                                    egui::vec2(34.0, 34.0),
                                                    egui::Sense::click(),
                                                );
                                            let open_dir_resp = open_dir_resp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(self.tr(
                                                    "Open skills folder",
                                                    "Ouvrir le dossier des skills",
                                                ));
                                            ui.painter().rect_filled(
                                                open_dir_r,
                                                7.0,
                                                if open_dir_resp.hovered() {
                                                    card_bg_hov
                                                } else {
                                                    box_bg
                                                },
                                            );
                                            ui.painter().rect_stroke(
                                                open_dir_r,
                                                7.0,
                                                egui::Stroke::new(1.0, box_border),
                                                egui::StrokeKind::Inside,
                                            );
                                            theme::folder(
                                                ui.painter(),
                                                egui::Rect::from_center_size(
                                                    open_dir_r.center(),
                                                    egui::vec2(12.5, 12.5),
                                                ),
                                                if open_dir_resp.hovered() {
                                                    TEXT
                                                } else {
                                                    MUTED
                                                },
                                                false,
                                            );
                                            if open_dir_resp.clicked() {
                                                let dir = store::data_dir().join("skills");
                                                let _ = std::fs::create_dir_all(&dir);
                                                let _ = std::process::Command::new("explorer")
                                                    .arg(dir)
                                                    .spawn();
                                            }

                                            for (f_idx, f_label) in [
                                                (3u8, self.tr("Enabled", "Actifs")),
                                                (2u8, self.tr("Built-in", "Intégrés")),
                                                (1u8, self.tr("Custom", "Perso")),
                                                (0u8, self.tr("All", "Tous")),
                                            ] {
                                                let is_f = skill_filter == f_idx;
                                                let f_font = if is_f {
                                                    theme::semibold(11.5)
                                                } else {
                                                    egui::FontId::proportional(11.5)
                                                };
                                                let gal = ui.painter().layout_no_wrap(
                                                    f_label.clone(),
                                                    f_font.clone(),
                                                    if is_f { TEXT } else { MUTED },
                                                );
                                                let (p_rect, p_resp) = ui.allocate_exact_size(
                                                    egui::vec2(gal.size().x + 18.0, 34.0),
                                                    egui::Sense::click(),
                                                );
                                                let p_resp = p_resp.on_hover_cursor(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                                ui.painter().rect_filled(
                                                    p_rect,
                                                    7.0,
                                                    if is_f {
                                                        egui::Color32::from_rgb(0x25, 0x24, 0x21)
                                                    } else if p_resp.hovered() {
                                                        card_bg_hov
                                                    } else {
                                                        box_bg
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    p_rect,
                                                    7.0,
                                                    egui::Stroke::new(
                                                        1.0,
                                                        if is_f { GOLD } else { box_border },
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                                ui.painter().text(
                                                    p_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    &f_label,
                                                    f_font,
                                                    if is_f { TEXT } else { MUTED },
                                                );
                                                if p_resp.clicked() {
                                                    skill_filter = f_idx;
                                                }
                                            }
                                        },
                                    );
                                });

                                ui.add_space(16.0);

                                let q = search_query.trim().to_lowercase();
                                let filtered_skills: Vec<&crate::skills::Skill> = all_skills
                                    .iter()
                                    .filter(|s| {
                                        let enabled = !self.prefs.disabled_skills.contains(&s.name);
                                        match skill_filter {
                                            1 if s.builtin => return false,
                                            2 if !s.builtin => return false,
                                            3 if !enabled => return false,
                                            _ => {}
                                        }
                                        if !q.is_empty() {
                                            let in_name = s.name.to_lowercase().contains(&q);
                                            let in_desc = s.description.to_lowercase().contains(&q);
                                            let in_src = s.source.to_lowercase().contains(&q);
                                            if !in_name && !in_desc && !in_src {
                                                return false;
                                            }
                                        }
                                        true
                                    })
                                    .collect();

                                if filtered_skills.is_empty() {
                                    ui.add_space(20.0);
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "No matching skills found.",
                                            "Aucune compétence ne correspond à ce filtre.",
                                        ))
                                        .size(13.0)
                                        .color(MUTED),
                                    );
                                }

                                // ── Multi-Column Grid of Skill Cards (2 or 3 columns) ──
                                let card_h = 108.0;
                                for row_skills in filtered_skills.chunks(grid_cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = grid_gap;
                                        for skill in row_skills {
                                            let mut enabled =
                                                !self.prefs.disabled_skills.contains(&skill.name);
                                            let (card_rect, card_resp) = ui.allocate_exact_size(
                                                egui::vec2(col_w, card_h),
                                                egui::Sense::hover(),
                                            );
                                            let card_hovered = ui.rect_contains_pointer(card_rect)
                                                || card_resp.hovered();

                                            let (badge_txt, badge_col) = if skill.builtin {
                                                (self.tr("Built-in", "Intégré"), GOLD)
                                            } else if skill.source == "codex" {
                                                ("Codex".to_string(), GREEN)
                                            } else if skill.source == "claude" {
                                                (
                                                    "Claude".to_string(),
                                                    egui::Color32::from_rgb(0xD9, 0x77, 0x57),
                                                )
                                            } else if skill.source == "gemini" {
                                                ("Gemini".to_string(), BLUE)
                                            } else if skill.source == "workspace" {
                                                (self.tr("Project", "Projet"), BLUE)
                                            } else {
                                                (self.tr("Custom", "Perso"), TEXT_SOFT)
                                            };

                                            ui.painter().rect_filled(
                                                card_rect,
                                                10.0,
                                                if card_hovered { card_bg_hov } else { card_bg },
                                            );
                                            ui.painter().rect_stroke(
                                                card_rect,
                                                10.0,
                                                egui::Stroke::new(
                                                    1.0,
                                                    if card_hovered {
                                                        badge_col.gamma_multiply(0.55)
                                                    } else {
                                                        card_border
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );

                                            // Top-Left Category Icon Badge (32x32)
                                            let icon_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    card_rect.left() + 14.0,
                                                    card_rect.top() + 14.0,
                                                ),
                                                egui::vec2(32.0, 32.0),
                                            );
                                            Self::draw_extension_icon_badge(
                                                ui.painter(),
                                                icon_rect,
                                                &skill.name,
                                                &skill.source,
                                                if enabled { badge_col } else { DIM },
                                            );

                                            // Top-Right Toggle Switch (34x18)
                                            let toggle_rect = egui::Rect::from_center_size(
                                                egui::pos2(
                                                    card_rect.right() - 31.0,
                                                    card_rect.top() + 24.0,
                                                ),
                                                egui::vec2(34.0, 18.0),
                                            );
                                            let toggle_resp = ui
                                                .interact(
                                                    toggle_rect,
                                                    egui::Id::new(("skill-tog", &skill.name)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if toggle_resp.clicked() {
                                                enabled = !enabled;
                                                skill_toggles.push((skill.name.clone(), enabled));
                                            }
                                            let tog_fill = if enabled {
                                                GOLD
                                            } else {
                                                egui::Color32::from_rgb(0x30, 0x30, 0x2D)
                                            };
                                            ui.painter().rect_filled(toggle_rect, 9.0, tog_fill);
                                            let knob_x = if enabled {
                                                toggle_rect.right() - 9.0
                                            } else {
                                                toggle_rect.left() + 9.0
                                            };
                                            ui.painter().circle_filled(
                                                egui::pos2(knob_x, toggle_rect.center().y),
                                                7.0,
                                                if enabled {
                                                    egui::Color32::from_rgb(0x14, 0x14, 0x13)
                                                } else {
                                                    MUTED
                                                },
                                            );

                                            // Optional Folder / Delete action buttons on top-right (left of toggle) for non-builtin skills
                                            let mut right_actions_w = 54.0;
                                            if !skill.builtin {
                                                let del_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        toggle_rect.left() - 18.0,
                                                        toggle_rect.center().y,
                                                    ),
                                                    egui::vec2(28.0, 28.0),
                                                );
                                                let del_resp = ui
                                                    .interact(
                                                        del_rect,
                                                        egui::Id::new(("skill-del", &skill.name)),
                                                        egui::Sense::click(),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(self.tr(
                                                        "Delete skill",
                                                        "Supprimer cette compétence",
                                                    ));
                                                if del_resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        del_rect,
                                                        5.0,
                                                        RED.gamma_multiply(0.18),
                                                    );
                                                }
                                                theme::x(
                                                    ui.painter(),
                                                    del_rect.center(),
                                                    6.5,
                                                    if del_resp.hovered() { RED } else { MUTED },
                                                );
                                                if del_resp.clicked() {
                                                    delete_skill = Some(skill.name.clone());
                                                }
                                                right_actions_w += 32.0;

                                                if let Some(ref folder) = skill.folder {
                                                    let fld_rect = egui::Rect::from_center_size(
                                                        egui::pos2(
                                                            del_rect.left() - 16.0,
                                                            toggle_rect.center().y,
                                                        ),
                                                        egui::vec2(28.0, 28.0),
                                                    );
                                                    let fld_resp = ui
                                                        .interact(
                                                            fld_rect,
                                                            egui::Id::new((
                                                                "skill-fld",
                                                                &skill.name,
                                                            )),
                                                            egui::Sense::click(),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(
                                                            folder.display().to_string(),
                                                        );
                                                    if fld_resp.hovered() {
                                                        ui.painter().rect_filled(
                                                            fld_rect,
                                                            5.0,
                                                            box_bg,
                                                        );
                                                    }
                                                    theme::folder(
                                                        ui.painter(),
                                                        egui::Rect::from_center_size(
                                                            fld_rect.center(),
                                                            egui::vec2(11.0, 11.0),
                                                        ),
                                                        if fld_resp.hovered() {
                                                            TEXT
                                                        } else {
                                                            MUTED
                                                        },
                                                        false,
                                                    );
                                                    if fld_resp.clicked() {
                                                        let _ =
                                                            std::process::Command::new("explorer")
                                                                .arg(folder)
                                                                .spawn();
                                                    }
                                                    right_actions_w += 24.0;
                                                }
                                            }

                                            // Title + Source Pill
                                            let title_left = icon_rect.right() + 10.0;
                                            let title_max_right =
                                                card_rect.right() - right_actions_w;
                                            let title_rect = egui::Rect::from_min_max(
                                                egui::pos2(title_left, card_rect.top() + 12.0),
                                                egui::pos2(
                                                    title_max_right.max(title_left + 40.0),
                                                    card_rect.top() + 30.0,
                                                ),
                                            );
                                            self.draw_truncated(
                                                ui,
                                                title_rect,
                                                &skill.name,
                                                13.0,
                                                if enabled { TEXT } else { MUTED },
                                            );

                                            // Source Pill under title
                                            let badge_font = egui::FontId::proportional(10.0);
                                            let badge_gal = ui.painter().layout_no_wrap(
                                                badge_txt.clone(),
                                                badge_font.clone(),
                                                badge_col,
                                            );
                                            let pill_rect = egui::Rect::from_min_size(
                                                egui::pos2(title_left, card_rect.top() + 31.0),
                                                egui::vec2(badge_gal.size().x + 10.0, 16.0),
                                            );
                                            ui.painter().rect_filled(
                                                pill_rect,
                                                4.0,
                                                badge_col.gamma_multiply(0.12),
                                            );
                                            ui.painter().text(
                                                pill_rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                &badge_txt,
                                                badge_font,
                                                badge_col,
                                            );

                                            // 2-line Wrapped Description at bottom of card
                                            let clean_desc = skill
                                                .description
                                                .trim()
                                                .trim_start_matches('>')
                                                .trim_start_matches('|')
                                                .trim();
                                            let desc_to_show = if clean_desc.is_empty() {
                                                self.tr(
                                                    "Markdown instructions injected automatically when relevant.",
                                                    "Instructions Markdown injectées automatiquement au besoin.",
                                                )
                                            } else {
                                                clean_desc.to_string()
                                            };
                                            let desc_rect = egui::Rect::from_min_max(
                                                egui::pos2(
                                                    card_rect.left() + 14.0,
                                                    card_rect.top() + 56.0,
                                                ),
                                                egui::pos2(
                                                    card_rect.right() - 14.0,
                                                    card_rect.bottom() - 10.0,
                                                ),
                                            );
                                            Self::draw_two_line_text(
                                                ui,
                                                desc_rect,
                                                &desc_to_show,
                                                11.5,
                                                if enabled { TEXT_SOFT } else { DIM },
                                            );
                                        }
                                    });
                                    ui.add_space(grid_gap);
                                }
                            }
                            1 => {
                                // ── TAB 1: Serveurs MCP (Model Context Protocol) ──
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Connect Stdio, SSE, or HTTP Model Context Protocol servers (`mcp.json`).",
                                            "Connectez des serveurs Model Context Protocol (Stdio, SSE ou HTTP) rechargés à chaud.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(self.tr(
                                                    "Open mcp.json",
                                                    "Ouvrir mcp.json",
                                                ))
                                                .clicked()
                                            {
                                                let path = crate::mcp::McpConfig::path();
                                                if !path.exists() {
                                                    let _ = mcp_config.save();
                                                }
                                                let _ = std::process::Command::new("explorer")
                                                    .arg(format!("/select,{}", path.display()))
                                                    .spawn();
                                            }
                                        },
                                    );
                                });
                                ui.add_space(12.0);

                                // Clean full-width Add MCP bar
                                egui::Frame::NONE
                                    .fill(card_bg)
                                    .stroke(egui::Stroke::new(1.0, box_border))
                                    .corner_radius(10.0)
                                    .inner_margin(14.0)
                                    .show(ui, |ui| {
                                        ui.set_min_width(content_w - 28.0);
                                        ui.set_max_width(content_w - 28.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            let w_name = 160.0;
                                            let w_cmd = 210.0;
                                            let w_args =
                                                (content_w - 28.0 - w_name - w_cmd - 135.0)
                                                    .max(120.0);
                                            let hint_srv = self.tr("Server name", "Nom du serveur");
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.new_mcp_name)
                                                    .desired_width(w_name)
                                                    .hint_text(hint_srv),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.new_mcp_command,
                                                )
                                                .desired_width(w_cmd)
                                                .hint_text("npx / uvx / python / https://..."),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.new_mcp_args)
                                                    .desired_width(w_args)
                                                    .hint_text("args ou JSON {\"mcpServers\": ...}"),
                                            );
                                            if Self::gold_button(
                                                ui,
                                                &self.tr("+ Add", "+ Ajouter"),
                                            ) {
                                                let name = self.new_mcp_name.trim().to_string();
                                                let cmd = self.new_mcp_command.trim().to_string();
                                                let raw_args =
                                                    self.new_mcp_args.trim().to_string();
                                                let json_or_url = if cmd.starts_with('{')
                                                    || cmd.starts_with("http://")
                                                    || cmd.starts_with("https://")
                                                {
                                                    Some(cmd.as_str())
                                                } else if raw_args.starts_with('{')
                                                    || raw_args.starts_with("http://")
                                                    || raw_args.starts_with("https://")
                                                {
                                                    Some(raw_args.as_str())
                                                } else {
                                                    None
                                                };
                                                if let Some(snippet) = json_or_url {
                                                    match mcp_config
                                                        .import_json_or_url(&name, snippet)
                                                    {
                                                        Ok(_) => {
                                                            self.new_mcp_name.clear();
                                                            self.new_mcp_command.clear();
                                                            self.new_mcp_args.clear();
                                                            mcp_changed = true;
                                                        }
                                                        Err(err) => self.toast(err, true),
                                                    }
                                                } else if !name.is_empty() && !cmd.is_empty() {
                                                    let args: Vec<String> = raw_args
                                                        .split_whitespace()
                                                        .map(|s| s.to_string())
                                                        .collect();
                                                    mcp_config.servers.insert(
                                                        name,
                                                        crate::mcp::ServerConfig {
                                                            command: cmd,
                                                            args,
                                                            url: None,
                                                            headers:
                                                                std::collections::BTreeMap::new(),
                                                            env: std::collections::BTreeMap::new(),
                                                            enabled: true,
                                                        },
                                                    );
                                                    self.new_mcp_name.clear();
                                                    self.new_mcp_command.clear();
                                                    self.new_mcp_args.clear();
                                                    mcp_changed = true;
                                                }
                                            }
                                        });
                                    });

                                ui.add_space(16.0);

                                if mcp_config.servers.is_empty() {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "No MCP server configured yet. Click a preset below or use the form above:",
                                            "Aucun serveur MCP configuré. Ajoutez un serveur en 1 clic ou via le formulaire ci-dessus :",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                    ui.add_space(10.0);
                                    let presets = [
                                        (
                                            "filesystem",
                                            "npx",
                                            vec!["-y", "@modelcontextprotocol/server-filesystem", "."],
                                            "Accès structuré aux fichiers et dossiers locaux via MCP.",
                                        ),
                                        (
                                            "memory",
                                            "npx",
                                            vec!["-y", "@modelcontextprotocol/server-memory"],
                                            "Graphe de mémoire persistante inter-sessions pour l'agent.",
                                        ),
                                        (
                                            "sequential-thinking",
                                            "npx",
                                            vec!["-y", "@modelcontextprotocol/server-sequential-thinking"],
                                            "Raisonnement structuré étape par étape avec révision dynamique.",
                                        ),
                                    ];
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(grid_gap, grid_gap);
                                        for (p_name, p_cmd, p_args, p_desc) in presets {
                                            let (p_rect, p_resp) = ui.allocate_exact_size(
                                                egui::vec2(col_w, 96.0),
                                                egui::Sense::click(),
                                            );
                                            let p_resp = p_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                            ui.painter().rect_filled(
                                                p_rect,
                                                10.0,
                                                if p_resp.hovered() { card_bg_hov } else { card_bg },
                                            );
                                            ui.painter().rect_stroke(
                                                p_rect,
                                                10.0,
                                                egui::Stroke::new(
                                                    1.0,
                                                    if p_resp.hovered() { GOLD } else { card_border },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                            let ic = egui::Rect::from_min_size(
                                                egui::pos2(p_rect.left() + 14.0, p_rect.top() + 14.0),
                                                egui::vec2(30.0, 30.0),
                                            );
                                            Self::draw_extension_icon_badge(
                                                ui.painter(),
                                                ic,
                                                p_name,
                                                "mcp",
                                                GOLD,
                                            );
                                            ui.painter().text(
                                                egui::pos2(ic.right() + 10.0, p_rect.top() + 21.0),
                                                egui::Align2::LEFT_CENTER,
                                                p_name,
                                                theme::semibold(13.0),
                                                TEXT,
                                            );
                                            ui.painter().text(
                                                egui::pos2(p_rect.right() - 14.0, p_rect.top() + 21.0),
                                                egui::Align2::RIGHT_CENTER,
                                                "+ Ajouter",
                                                theme::semibold(11.5),
                                                GOLD,
                                            );
                                            let d_rect = egui::Rect::from_min_max(
                                                egui::pos2(p_rect.left() + 14.0, p_rect.top() + 50.0),
                                                egui::pos2(p_rect.right() - 14.0, p_rect.bottom() - 8.0),
                                            );
                                            Self::draw_two_line_text(ui, d_rect, p_desc, 11.5, TEXT_SOFT);
                                            if p_resp.clicked() {
                                                mcp_config.servers.insert(
                                                    p_name.to_string(),
                                                    crate::mcp::ServerConfig {
                                                        command: p_cmd.to_string(),
                                                        args: p_args.iter().map(|s| s.to_string()).collect(),
                                                        url: None,
                                                        headers: std::collections::BTreeMap::new(),
                                                        env: std::collections::BTreeMap::new(),
                                                        enabled: true,
                                                    },
                                                );
                                                mcp_changed = true;
                                            }
                                        }
                                    });
                                } else {
                                    let srv_names: Vec<String> =
                                        mcp_config.servers.keys().cloned().collect();
                                    let mut to_remove: Option<String> = None;
                                    for row_names in srv_names.chunks(grid_cols) {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = grid_gap;
                                            for srv_name in row_names {
                                                if let Some(srv) =
                                                    mcp_config.servers.get_mut(srv_name)
                                                {
                                                    let (row_rect, row_resp) = ui
                                                        .allocate_exact_size(
                                                            egui::vec2(col_w, 96.0),
                                                            egui::Sense::hover(),
                                                        );
                                                    let hovered =
                                                        ui.rect_contains_pointer(row_rect)
                                                            || row_resp.hovered();
                                                    ui.painter().rect_filled(
                                                        row_rect,
                                                        10.0,
                                                        if hovered { card_bg_hov } else { card_bg },
                                                    );
                                                    ui.painter().rect_stroke(
                                                        row_rect,
                                                        10.0,
                                                        egui::Stroke::new(
                                                            1.0,
                                                            if hovered {
                                                                GOLD.gamma_multiply(0.55)
                                                            } else {
                                                                card_border
                                                            },
                                                        ),
                                                        egui::StrokeKind::Inside,
                                                    );

                                                    let ic_rect = egui::Rect::from_min_size(
                                                        egui::pos2(
                                                            row_rect.left() + 14.0,
                                                            row_rect.top() + 14.0,
                                                        ),
                                                        egui::vec2(30.0, 30.0),
                                                    );
                                                    Self::draw_extension_icon_badge(
                                                        ui.painter(),
                                                        ic_rect,
                                                        srv_name,
                                                        "mcp",
                                                        if srv.enabled { GOLD } else { DIM },
                                                    );

                                                    let toggle_rect = egui::Rect::from_center_size(
                                                        egui::pos2(
                                                            row_rect.right() - 31.0,
                                                            row_rect.top() + 24.0,
                                                        ),
                                                        egui::vec2(34.0, 18.0),
                                                    );
                                                    let toggle_resp = ui
                                                        .interact(
                                                            toggle_rect,
                                                            egui::Id::new(("mcp-tog", srv_name)),
                                                            egui::Sense::click(),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                    if toggle_resp.clicked() {
                                                        srv.enabled = !srv.enabled;
                                                        mcp_changed = true;
                                                    }
                                                    ui.painter().rect_filled(
                                                        toggle_rect,
                                                        9.0,
                                                        if srv.enabled {
                                                            GOLD
                                                        } else {
                                                            egui::Color32::from_rgb(0x30, 0x30, 0x2D)
                                                        },
                                                    );
                                                    let knob_x = if srv.enabled {
                                                        toggle_rect.right() - 9.0
                                                    } else {
                                                        toggle_rect.left() + 9.0
                                                    };
                                                    ui.painter().circle_filled(
                                                        egui::pos2(knob_x, toggle_rect.center().y),
                                                        7.0,
                                                        if srv.enabled {
                                                            egui::Color32::from_rgb(0x14, 0x14, 0x13)
                                                        } else {
                                                            MUTED
                                                        },
                                                    );

                                                    let del_rect = egui::Rect::from_center_size(
                                                        egui::pos2(
                                                            toggle_rect.left() - 18.0,
                                                            toggle_rect.center().y,
                                                        ),
                                                        egui::vec2(28.0, 28.0),
                                                    );
                                                    let del_resp = ui
                                                        .interact(
                                                            del_rect,
                                                            egui::Id::new(("mcp-del", srv_name)),
                                                            egui::Sense::click(),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                    if del_resp.hovered() {
                                                        ui.painter().rect_filled(
                                                            del_rect,
                                                            5.0,
                                                            RED.gamma_multiply(0.16),
                                                        );
                                                    }
                                                    theme::x(
                                                        ui.painter(),
                                                        del_rect.center(),
                                                        6.5,
                                                        if del_resp.hovered() {
                                                            RED
                                                        } else {
                                                            MUTED
                                                        },
                                                    );
                                                    if del_resp.clicked() {
                                                        to_remove = Some(srv_name.clone());
                                                    }

                                                    ui.painter().text(
                                                        egui::pos2(
                                                            ic_rect.right() + 10.0,
                                                            row_rect.top() + 21.0,
                                                        ),
                                                        egui::Align2::LEFT_CENTER,
                                                        srv_name,
                                                        theme::semibold(13.0),
                                                        TEXT,
                                                    );
                                                    let target_rect = egui::Rect::from_min_max(
                                                        egui::pos2(
                                                            row_rect.left() + 14.0,
                                                            row_rect.top() + 52.0,
                                                        ),
                                                        egui::pos2(
                                                            row_rect.right() - 14.0,
                                                            row_rect.bottom() - 8.0,
                                                        ),
                                                    );
                                                    Self::draw_two_line_text(
                                                        ui,
                                                        target_rect,
                                                        &srv.display_target(),
                                                        11.5,
                                                        DIM,
                                                    );
                                                }
                                            }
                                        });
                                        ui.add_space(grid_gap);
                                    }
                                    if let Some(rem) = to_remove {
                                        mcp_config.servers.remove(&rem);
                                        mcp_changed = true;
                                    }
                                }

                                if mcp_changed {
                                    if let Err(err) = mcp_config.save() {
                                        self.toast(err, true);
                                    } else {
                                        self.invalidate_customize_cache();
                                        self.toast(
                                            self.tr(
                                                "MCP config saved (live reloaded).",
                                                "Configuration MCP enregistrée.",
                                            ),
                                            false,
                                        );
                                    }
                                }
                            }
                            2 => {
                                // ── TAB 2: Outils natifs de l'agent (Multi-Column Grid) ──
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Enable or disable built-in tools available to the agent during conversations.",
                                        "Activez ou désactivez les outils natifs mis à disposition de l'agent.",
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                ui.add_space(14.0);

                                for row_tools in tools_defs.chunks(grid_cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = grid_gap;
                                        for tool in row_tools {
                                            let name = tool["function"]["name"]
                                                .as_str()
                                                .unwrap_or("")
                                                .to_string();
                                            let description = tool["function"]["description"]
                                                .as_str()
                                                .unwrap_or("");
                                            let locked = name == "finish";
                                            let mut enabled = locked
                                                || !self.prefs.disabled_tools.contains(&name);

                                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                                egui::vec2(col_w, 102.0),
                                                egui::Sense::hover(),
                                            );
                                            let hovered = ui.rect_contains_pointer(row_rect)
                                                || row_resp.hovered();
                                            ui.painter().rect_filled(
                                                row_rect,
                                                10.0,
                                                if hovered { card_bg_hov } else { card_bg },
                                            );
                                            ui.painter().rect_stroke(
                                                row_rect,
                                                10.0,
                                                egui::Stroke::new(
                                                    1.0,
                                                    if hovered {
                                                        GOLD.gamma_multiply(0.55)
                                                    } else {
                                                        card_border
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );

                                            let ic_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    row_rect.left() + 14.0,
                                                    row_rect.top() + 14.0,
                                                ),
                                                egui::vec2(30.0, 30.0),
                                            );
                                            Self::draw_extension_icon_badge(
                                                ui.painter(),
                                                ic_rect,
                                                &name,
                                                "tool",
                                                if enabled { GOLD } else { DIM },
                                            );

                                            let toggle_rect = egui::Rect::from_center_size(
                                                egui::pos2(
                                                    row_rect.right() - 31.0,
                                                    row_rect.top() + 24.0,
                                                ),
                                                egui::vec2(34.0, 18.0),
                                            );
                                            let toggle_resp = ui
                                                .interact(
                                                    toggle_rect,
                                                    egui::Id::new(("tool-tog", &name)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if !locked && toggle_resp.clicked() {
                                                enabled = !enabled;
                                                tool_toggles.push((name.clone(), enabled));
                                            }
                                            ui.painter().rect_filled(
                                                toggle_rect,
                                                9.0,
                                                if enabled {
                                                    GOLD
                                                } else {
                                                    egui::Color32::from_rgb(0x30, 0x30, 0x2D)
                                                },
                                            );
                                            let knob_x = if enabled {
                                                toggle_rect.right() - 9.0
                                            } else {
                                                toggle_rect.left() + 9.0
                                            };
                                            ui.painter().circle_filled(
                                                egui::pos2(knob_x, toggle_rect.center().y),
                                                7.0,
                                                if enabled {
                                                    egui::Color32::from_rgb(0x14, 0x14, 0x13)
                                                } else {
                                                    MUTED
                                                },
                                            );

                                            ui.painter().text(
                                                egui::pos2(
                                                    ic_rect.right() + 10.0,
                                                    row_rect.top() + 21.0,
                                                ),
                                                egui::Align2::LEFT_CENTER,
                                                &name,
                                                egui::FontId::monospace(12.5),
                                                if enabled { TEXT } else { MUTED },
                                            );

                                            let desc_rect = egui::Rect::from_min_max(
                                                egui::pos2(
                                                    row_rect.left() + 14.0,
                                                    row_rect.top() + 52.0,
                                                ),
                                                egui::pos2(
                                                    row_rect.right() - 14.0,
                                                    row_rect.bottom() - 8.0,
                                                ),
                                            );
                                            Self::draw_two_line_text(
                                                ui,
                                                desc_rect,
                                                description,
                                                11.5,
                                                if enabled { TEXT_SOFT } else { DIM },
                                            );
                                        }
                                    });
                                    ui.add_space(grid_gap);
                                }
                            }
                            _ => {
                                // ── TAB 3: Plugins & Extensions (Multi-Column Grid) ──
                                let mut all_plugin_cards: Vec<(String, String, Option<std::path::PathBuf>, bool)> = Vec::new();
                                all_plugin_cards.push((
                                    "GitHub".to_string(),
                                    self.tr(
                                        "Built-in GitHub repository, branch & pull request integration.",
                                        "Intégration native des dépôts, branches et pull requests GitHub.",
                                    ),
                                    None,
                                    true,
                                ));
                                for (folder, list) in [
                                    ("plugins", &plugins_list),
                                    ("extensions", &extensions_list),
                                ] {
                                    for item in list {
                                        let item_dir = store::data_dir().join(folder).join(item);
                                        all_plugin_cards.push((
                                            item.clone(),
                                            item_dir.display().to_string(),
                                            Some(item_dir),
                                            false,
                                        ));
                                    }
                                }

                                for row_plgs in all_plugin_cards.chunks(grid_cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = grid_gap;
                                        for (p_name, p_desc, p_dir, is_gh) in row_plgs {
                                            let mut enabled = if *is_gh {
                                                self.github.enabled
                                            } else {
                                                !self
                                                    .prefs
                                                    .disabled_plugins
                                                    .iter()
                                                    .any(|p| p.eq_ignore_ascii_case(p_name))
                                            };
                                            let (p_rect, p_resp) = ui.allocate_exact_size(
                                                egui::vec2(col_w, 104.0),
                                                egui::Sense::hover(),
                                            );
                                            let hovered = ui.rect_contains_pointer(p_rect)
                                                || p_resp.hovered();
                                            ui.painter().rect_filled(
                                                p_rect,
                                                10.0,
                                                if hovered { card_bg_hov } else { card_bg },
                                            );
                                            ui.painter().rect_stroke(
                                                p_rect,
                                                10.0,
                                                egui::Stroke::new(
                                                    1.0,
                                                    if hovered {
                                                        GOLD.gamma_multiply(0.55)
                                                    } else {
                                                        card_border
                                                    },
                                                ),
                                                egui::StrokeKind::Inside,
                                            );

                                            let ic_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    p_rect.left() + 14.0,
                                                    p_rect.top() + 14.0,
                                                ),
                                                egui::vec2(30.0, 30.0),
                                            );
                                            Self::draw_extension_icon_badge(
                                                ui.painter(),
                                                ic_rect,
                                                p_name,
                                                "plugin",
                                                if enabled { GOLD } else { DIM },
                                            );

                                            let p_tog = egui::Rect::from_center_size(
                                                egui::pos2(
                                                    p_rect.right() - 31.0,
                                                    p_rect.top() + 24.0,
                                                ),
                                                egui::vec2(34.0, 18.0),
                                            );
                                            let p_tog_resp = ui
                                                .interact(
                                                    p_tog,
                                                    egui::Id::new(("plg-tog", p_name)),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if p_tog_resp.clicked() {
                                                enabled = !enabled;
                                                if *is_gh {
                                                    github_plugin_toggle = Some(enabled);
                                                } else {
                                                    plugin_toggles
                                                        .push((p_name.clone(), enabled));
                                                }
                                            }
                                            ui.painter().rect_filled(
                                                p_tog,
                                                9.0,
                                                if enabled {
                                                    GOLD
                                                } else {
                                                    egui::Color32::from_rgb(0x30, 0x30, 0x2D)
                                                },
                                            );
                                            let knob_x = if enabled {
                                                p_tog.right() - 9.0
                                            } else {
                                                p_tog.left() + 9.0
                                            };
                                            ui.painter().circle_filled(
                                                egui::pos2(knob_x, p_tog.center().y),
                                                7.0,
                                                if enabled {
                                                    egui::Color32::from_rgb(0x14, 0x14, 0x13)
                                                } else {
                                                    MUTED
                                                },
                                            );

                                            if *is_gh {
                                                let cfg_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        p_tog.left() - 48.0,
                                                        p_tog.center().y,
                                                    ),
                                                    egui::vec2(78.0, 24.0),
                                                );
                                                let cfg_resp = ui
                                                    .interact(
                                                        cfg_rect,
                                                        egui::Id::new("plugin-gh-cfg"),
                                                        egui::Sense::click(),
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                ui.painter().rect_filled(
                                                    cfg_rect,
                                                    6.0,
                                                    if cfg_resp.hovered() {
                                                        card_bg_hov
                                                    } else {
                                                        box_bg
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    cfg_rect,
                                                    6.0,
                                                    egui::Stroke::new(
                                                        1.0,
                                                        if cfg_resp.hovered() {
                                                            GOLD
                                                        } else {
                                                            box_border
                                                        },
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                                ui.painter().text(
                                                    cfg_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    self.tr("Configure", "Configurer"),
                                                    egui::FontId::proportional(11.0),
                                                    TEXT,
                                                );
                                                if cfg_resp.clicked() {
                                                    self.open_settings();
                                                    self.settings_section = 1;
                                                }
                                            } else if let Some(ref dir) = p_dir {
                                                let fld_rect = egui::Rect::from_center_size(
                                                    egui::pos2(
                                                        p_tog.left() - 18.0,
                                                        p_tog.center().y,
                                                    ),
                                                    egui::vec2(28.0, 28.0),
                                                );
                                                let fld_resp = ui
                                                    .interact(
                                                        fld_rect,
                                                        egui::Id::new(("plg-fld", p_name)),
                                                        egui::Sense::click(),
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                theme::folder(
                                                    ui.painter(),
                                                    egui::Rect::from_center_size(
                                                        fld_rect.center(),
                                                        egui::vec2(11.5, 11.5),
                                                    ),
                                                    if fld_resp.hovered() {
                                                        TEXT
                                                    } else {
                                                        MUTED
                                                    },
                                                    false,
                                                );
                                                if fld_resp.clicked() {
                                                    let _ = std::process::Command::new("explorer")
                                                        .arg(dir)
                                                        .spawn();
                                                }
                                            }

                                            ui.painter().text(
                                                egui::pos2(
                                                    ic_rect.right() + 10.0,
                                                    p_rect.top() + 21.0,
                                                ),
                                                egui::Align2::LEFT_CENTER,
                                                p_name,
                                                theme::semibold(13.0),
                                                TEXT,
                                            );
                                            let d_rect = egui::Rect::from_min_max(
                                                egui::pos2(
                                                    p_rect.left() + 14.0,
                                                    p_rect.top() + 52.0,
                                                ),
                                                egui::pos2(
                                                    p_rect.right() - 14.0,
                                                    p_rect.bottom() - 8.0,
                                                ),
                                            );
                                            Self::draw_two_line_text(
                                                ui,
                                                d_rect,
                                                p_desc,
                                                11.5,
                                                if enabled { TEXT_SOFT } else { DIM },
                                            );
                                        }
                                    });
                                    ui.add_space(grid_gap);
                                }
                            }
                        }

                        ui.add_space(36.0);
                    });
                });
            });

        ui.ctx().data_mut(|d| {
            d.insert_temp(tab_id, active_tab);
            d.insert_temp(filter_id, skill_filter);
            d.insert_temp(gh_open_id, gh_import_open);
            d.insert_temp(search_id, search_query);
        });

        if let Some(gh_on) = github_plugin_toggle {
            self.github.enabled = gh_on;
            let _ = crate::github::save_settings(&self.github);
        }
        for (name, enabled) in plugin_toggles {
            if enabled {
                self.prefs
                    .disabled_plugins
                    .retain(|p| !p.eq_ignore_ascii_case(&name));
            } else if !self
                .prefs
                .disabled_plugins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&name))
            {
                self.prefs.disabled_plugins.push(name);
            }
            crate::skills::invalidate_skills_cache();
            self.save_prefs();
        }
        for (name, enabled) in tool_toggles {
            if enabled {
                self.prefs.disabled_tools.retain(|t| t != &name);
            } else if !self.prefs.disabled_tools.contains(&name) {
                self.prefs.disabled_tools.push(name);
            }
            self.save_prefs();
        }
        for (name, enabled) in skill_toggles {
            if enabled {
                self.prefs.disabled_skills.retain(|s| s != &name);
            } else if !self.prefs.disabled_skills.contains(&name) {
                self.prefs.disabled_skills.push(name);
            }
            self.save_prefs();
        }
        if let Some(name) = delete_skill {
            if let Err(err) = crate::skills::delete_user_skill(&name) {
                self.toast(err, true);
            } else {
                self.toast(self.tr("Skill deleted.", "Compétence supprimée."), false);
            }
        }
    }

    pub(super) fn draw_automations(&mut self, ui: &mut egui::Ui) {
        self.refresh_automations();
        let mut run: Option<String> = None;
        let mut remove: Option<(String, String)> = None;
        let mut toggle: Option<(String, bool)> = None;
        let mut create = false;
        let card_bg = egui::Color32::from_rgb(0x18, 0x18, 0x16);
        let card_border = egui::Color32::from_rgb(0x24, 0x24, 0x22);

        egui::ScrollArea::vertical()
            .id_salt("automations-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 96.0).clamp(360.0, 860.0);
                let left_pad = ((avail_w - content_w) * 0.5).max(24.0);

                ui.add_space(54.0);
                ui.horizontal(|ui| {
                    ui.add_space(left_pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);
                        ui.horizontal(|ui| {
                            self.draw_screen_back_button(ui, "automations-back");
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        self.tr("Automations", "Automatisations"),
                                    )
                                    .font(theme::semibold(20.0))
                                    .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Save recurring prompts and launch them in one click.",
                                        "Enregistrez des instructions récurrentes pour les lancer en un clic.",
                                    ))
                                    .size(13.0)
                                    .color(MUTED),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let btn = egui::Button::new(
                                        egui::RichText::new(self.tr(
                                            "+ New automation",
                                            "+ Nouvelle automatisation",
                                        ))
                                        .font(theme::semibold(12.0))
                                        .color(egui::Color32::from_rgb(0x14, 0x14, 0x13)),
                                    )
                                    .fill(GOLD)
                                    .corner_radius(7.0);
                                    if ui.add(btn).clicked() {
                                        create = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(24.0);
                        let sep_y = ui.cursor().top();
                        let col_left = ui.cursor().left();
                        ui.painter().hline(
                            col_left..=(col_left + content_w),
                            sep_y,
                            egui::Stroke::new(1.0, BORDER),
                        );
                        ui.add_space(16.0);

                        if self.automations.is_empty() {
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "No automations yet. Create one to run a saved prompt as a conversation.",
                                    "Aucune automatisation enregistrée.",
                                ))
                                .size(13.0)
                                .color(MUTED),
                            );
                        }
                        for automation in self.automations.clone() {
                            egui::Frame::NONE
                                .fill(card_bg)
                                .stroke(egui::Stroke::new(1.0, card_border))
                                .corner_radius(8.0)
                                .inner_margin(14.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(content_w - 28.0);
                                    ui.set_max_width(content_w - 28.0);
                                    ui.horizontal(|ui| {
                                        let mut enabled = automation.enabled;
                                        if Self::toggle_switch(ui, &mut enabled) {
                                            toggle = Some((automation.id.clone(), enabled));
                                        }
                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new(&automation.name)
                                                .font(theme::semibold(13.5))
                                                .color(TEXT),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(self.tr(
                                                                "Delete",
                                                                "Supprimer",
                                                            ))
                                                            .color(RED),
                                                        )
                                                        .min_size(egui::vec2(28.0, 28.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    remove = Some((
                                                        automation.id.clone(),
                                                        automation.name.clone(),
                                                    ));
                                                }
                                                if Self::gold_button(
                                                    ui,
                                                    &self.tr("Run", "Lancer"),
                                                ) {
                                                    run = Some(automation.prompt.clone());
                                                }
                                            },
                                        );
                                    });
                                    if !automation.prompt.trim().is_empty() {
                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new(&automation.prompt)
                                                .size(12.5)
                                                .color(TEXT_SOFT),
                                        );
                                    }
                                });
                            ui.add_space(8.0);
                        }
                        ui.add_space(20.0);
                    });
                });
            });
        if create {
            self.automation_dialog = true;
            self.automation_name.clear();
            self.automation_prompt.clear();
        }
        if let Some((id, enabled)) = toggle {
            let _ = store::set_automation_enabled(&id, enabled);
            self.refresh_automations();
        }
        if let Some((id, name)) = remove {
            self.confirm = Some(ConfirmKind::DeleteAutomation { id, name });
        }
        if let Some(prompt) = run {
            let working_dir = self.selected_workspace.as_ref().map(|w| w.path.clone());
            self.stash_current_draft();
            self.screen = Screen::Home;
            self.create_conversation(Some(prompt), working_dir);
        }
        self.draw_automation_dialog(ui.ctx());
    }

    pub(super) fn draw_automation_dialog(&mut self, ctx: &egui::Context) {
        if !self.automation_dialog {
            return;
        }
        let mut open = true;
        if draw_modal_backdrop(ctx, "automation-modal-backdrop") {
            open = false;
        }
        egui::Window::new(self.tr("New automation", "Nouvelle automatisation"))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(egui::RichText::new(self.tr("Name", "Nom")).size(12.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.automation_name).desired_width(f32::INFINITY));
                ui.add_space(8.0);
                ui.label(egui::RichText::new(self.tr("Prompt", "Prompt")).size(12.0).color(MUTED));
                ui.add(
                    egui::TextEdit::multiline(&mut self.automation_prompt)
                        .desired_width(f32::INFINITY)
                        .desired_rows(5),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button(self.i18n.t("BUTTON$CANCEL")).clicked() {
                        self.automation_dialog = false;
                    }
                    let save = ui.add(
                        egui::Button::new(egui::RichText::new(self.i18n.t("BUTTON$SAVE")).color(BASE)).fill(ACCENT),
                    );
                    if save.clicked() {
                        let name = if self.automation_name.trim().is_empty() {
                            self.tr("Automation", "Automatisation")
                        } else {
                            self.automation_name.trim().to_string()
                        };
                        let model = self.llm.model();
                        match store::create_automation(&name, self.automation_prompt.trim(), &model) {
                            Ok(()) => {
                                self.automation_dialog = false;
                                self.refresh_automations();
                            }
                            Err(error) => self.toast(error, true),
                        }
                    }
                });
            });
        if !open {
            self.automation_dialog = false;
        }
    }
    pub(super) fn gold_button(ui: &mut egui::Ui, label: &str) -> bool {
        let font = egui::FontId::proportional(13.0);
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, egui::Color32::from_rgb(0x1A, 0x1A, 0x1A));
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(galley.size().x + 28.0, 30.0),
            egui::Sense::click(),
        );
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            6.0,
            if response.hovered() { GOLD.gamma_multiply(1.08) } else { GOLD },
        );
        ui.painter().galley(
            egui::pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
            galley,
            egui::Color32::from_rgb(0x1A, 0x1A, 0x1A),
        );
        response.clicked()
    }

    pub(super) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(34.0, 18.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            *on = !*on;
        }
        let fill = if *on { GOLD } else { egui::Color32::from_rgb(0x3A, 0x3A, 0x3A) };
        ui.painter().rect_filled(rect, 9.0, fill);
        let knob_x = if *on { rect.right() - 9.0 } else { rect.left() + 9.0 };
        ui.painter().circle_filled(egui::pos2(knob_x, rect.center().y), 7.0, if *on { egui::Color32::from_rgb(0x1A, 0x1A, 0x1A) } else { MUTED });
        response.clicked()
    }

    pub(super) fn dialog_header(ui: &mut egui::Ui, title: &str) -> bool {
        let mut closed = false;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).font(theme::semibold(17.0)).color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    ui.painter().rect_filled(rect, 6.0, SURFACE_RAISED);
                }
                theme::x(
                    ui.painter(),
                    rect.center(),
                    9.0,
                    if response.hovered() { TEXT } else { MUTED },
                );
                if response.clicked() {
                    closed = true;
                }
            });
        });
        closed
    }
    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        // Normalize legacy section indices: 9 -> 1 (GitHub), >2 -> 0 (Modèle IA)
        if self.settings_section == 9 {
            self.settings_section = 1;
        } else if self.settings_section > 2 {
            self.settings_section = 0;
        }

        // Initialize settings_provider from active provider only once if empty
        if self.settings_provider.trim().is_empty() {
            self.settings_provider = self.llm.active.clone();
            let entry = self.llm.entry_mut(&self.settings_provider.clone()).clone();
            self.settings_api_key = entry.api_key;
            self.settings_model = if entry.model.is_empty() {
                providers::provider(&self.settings_provider)
                    .default_model
                    .to_string()
            } else {
                entry.model
            };
            self.settings_base_url = entry.base_url;
        }

        egui::ScrollArea::vertical()
            .id_salt("settings-content")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 96.0).clamp(360.0, 760.0);
                let left_pad = ((avail_w - content_w) * 0.5).max(24.0);
                let top_pad = ((ui.available_height() - 560.0) * 0.25).clamp(48.0, 110.0);

                ui.add_space(top_pad);
                ui.horizontal(|ui| {
                    ui.add_space(left_pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);

                        // Back + Title & Subtitle matching 04 · Paramètres (image_4.png)
                        ui.horizontal(|ui| {
                            self.draw_screen_back_button(ui, "settings-back");
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(self.tr("Settings", "Paramètres"))
                                    .font(theme::semibold(20.0))
                                    .color(TEXT),
                            );
                        });
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Configure your AI model, default reasoning effort, and GitHub.",
                                "Configuration du modèle, du niveau d'effort par défaut et de GitHub.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );

                        ui.add_space(28.0);

                        // Horizontal underline tabs: Modèle IA | GitHub | Apparence
                        let tabs = [
                            (0usize, self.tr("AI Model", "Modèle IA")),
                            (1usize, self.tr("GitHub", "GitHub")),
                            (2usize, self.tr("Appearance", "Apparence")),
                        ];
                        let (tabs_rect, _) = ui.allocate_exact_size(
                            egui::vec2(content_w, 30.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().hline(
                            tabs_rect.x_range(),
                            tabs_rect.bottom(),
                            egui::Stroke::new(1.0, BORDER),
                        );

                        let mut tab_x = tabs_rect.left();
                        let mut active_u_x = tabs_rect.left();
                        let mut active_u_w = 64.0;
                        for (idx, label) in tabs {
                            let active = self.settings_section == idx;
                            let font = if active {
                                theme::semibold(13.0)
                            } else {
                                egui::FontId::proportional(13.0)
                            };
                            let galley = ui.painter().layout_no_wrap(
                                label.clone(),
                                font.clone(),
                                if active { TEXT } else { MUTED },
                            );
                            let tab_w = galley.size().x + 4.0;
                            let item_rect = egui::Rect::from_min_max(
                                egui::pos2(tab_x, tabs_rect.top()),
                                egui::pos2(tab_x + tab_w, tabs_rect.bottom()),
                            );
                            let resp = ui
                                .interact(
                                    item_rect.expand2(egui::vec2(6.0, 2.0)),
                                    egui::Id::new(("settings-tab", idx)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let col = if active || resp.hovered() { TEXT } else { MUTED };
                            ui.painter().text(
                                egui::pos2(tab_x, tabs_rect.top() + 10.0),
                                egui::Align2::LEFT_CENTER,
                                &label,
                                font,
                                col,
                            );
                            if active {
                                active_u_x = tab_x;
                                active_u_w = galley.size().x;
                            }
                            if resp.clicked() {
                                self.settings_section = idx;
                            }
                            tab_x += tab_w + 28.0;
                        }
                        let anim_u_x = ui.ctx().animate_value_with_time(
                            egui::Id::new("settings-tab-u-x"),
                            active_u_x,
                            0.18,
                        );
                        let anim_u_w = ui.ctx().animate_value_with_time(
                            egui::Id::new("settings-tab-u-w"),
                            active_u_w,
                            0.18,
                        );
                        ui.painter().hline(
                            anim_u_x..=(anim_u_x + anim_u_w),
                            tabs_rect.bottom() - 1.0,
                            egui::Stroke::new(2.0, GOLD),
                        );

                        ui.add_space(16.0);

                        let box_w = 320.0f32.min(content_w * 0.48);
                        let box_h = 38.0;
                        let box_bg = egui::Color32::from_rgb(0x1C, 0x1C, 0x1A);
                        let box_border = egui::Color32::from_rgb(0x2A, 0x2A, 0x27);
                        let sep_col = egui::Color32::from_rgb(0x1E, 0x1E, 0x1C);

                        match self.settings_section {
                            0 => {
                                // ── Row 0: Connexion par fournisseur (Grille 3x3 équilibrée) ──
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Configure a provider (does not interrupt active chats)",
                                        "Configurer ou tester un fournisseur (ne change pas le chat actif en direct)",
                                    ))
                                    .font(theme::semibold(12.0))
                                    .color(MUTED),
                                );
                                ui.add_space(8.0);
                                let mut switch_to_provider: Option<(&'static str, bool)> = None;
                                let card_w = ((content_w - 16.0) / 3.0).max(110.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                    for info in providers::PROVIDERS {
                                        let is_selected = self.settings_provider == info.id;
                                        let is_default_prov = self.llm.active == info.id;
                                        let has_key = self
                                            .llm
                                            .providers
                                            .get(info.id)
                                            .is_some_and(|e| !e.api_key.trim().is_empty())
                                            || providers::is_local_provider(info.id);
                                        let short_title = match info.id {
                                            "gemini" => "Gemini",
                                            "claude" => "Claude",
                                            "chatgpt" => "ChatGPT",
                                            "deepseek" => "DeepSeek",
                                            "qwen" => "Qwen",
                                            "kimi" => "Kimi",
                                            "mimo" => "MiMo",
                                            "openrouter" => "OpenRouter",
                                            "opencode" => "OpenCode",
                                            "ollama" => "Ollama",
                                            "local" => "Local",
                                            _ => info.label,
                                        };
                                        let account_sub = match info.id {
                                            "gemini" => "Google",
                                            "claude" => "Anthropic / CLI",
                                            "chatgpt" => "OpenAI",
                                            "deepseek" => "DeepSeek",
                                            "qwen" => "Alibaba",
                                            "kimi" => "Moonshot AI",
                                            "mimo" => "Xiaomi",
                                            "openrouter" => "Multi-LLM",
                                            "opencode" => "Zen API",
                                            "ollama" => "Local",
                                            "local" => "Strata / Local",
                                            _ => "API",
                                        };
                                        let (card_r, card_resp) = ui.allocate_exact_size(
                                            egui::vec2(card_w, 56.0),
                                            egui::Sense::click(),
                                        );
                                        let card_resp = card_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(format!(
                                                "{} — {}",
                                                info.label,
                                                if has_key {
                                                    self.tr("Connected", "Connecté")
                                                } else {
                                                    self.tr(
                                                        "Click to configure or connect",
                                                        "Cliquer pour configurer ou connecter",
                                                    )
                                                }
                                            ));
                                        let brand_col = theme::provider_brand_color(info.id);
                                        ui.painter().rect_filled(
                                            card_r,
                                            9.0,
                                            if is_selected {
                                                egui::Color32::from_rgb(0x23, 0x20, 0x1D)
                                            } else if card_resp.hovered() {
                                                egui::Color32::from_rgb(0x20, 0x20, 0x1E)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            card_r,
                                            9.0,
                                            egui::Stroke::new(
                                                if is_selected { 1.5 } else { 1.0 },
                                                if is_selected {
                                                    GOLD
                                                } else if card_resp.hovered() {
                                                    brand_col
                                                } else {
                                                    box_border
                                                },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        // Connected status dot on top-right
                                        let dot_col = if has_key {
                                            SUCCESS
                                        } else {
                                            egui::Color32::from_rgb(0x45, 0x44, 0x40)
                                        };
                                        ui.painter().circle_filled(
                                            egui::pos2(card_r.right() - 10.0, card_r.top() + 10.0),
                                            3.0,
                                            dot_col,
                                        );
                                        // Vector provider logo on left
                                        let icon_center = egui::pos2(
                                            card_r.left() + 20.0,
                                            card_r.center().y,
                                        );
                                        ui.painter().circle_filled(
                                            icon_center,
                                            13.0,
                                            egui::Color32::from_rgba_unmultiplied(
                                                brand_col.r(),
                                                brand_col.g(),
                                                brand_col.b(),
                                                26,
                                            ),
                                        );
                                        theme::provider_icon(
                                            ui.painter(),
                                            info.id,
                                            icon_center,
                                            14.0,
                                            brand_col,
                                        );
                                        ui.painter().text(
                                            egui::pos2(card_r.left() + 40.0, card_r.center().y - 6.5),
                                            egui::Align2::LEFT_CENTER,
                                            short_title,
                                            theme::semibold(12.0),
                                            if is_selected { TEXT } else { TEXT_SOFT },
                                        );
                                        let sub_label = if is_default_prov {
                                            format!("{account_sub} · Défaut")
                                        } else {
                                            account_sub.to_string()
                                        };
                                        ui.painter().text(
                                            egui::pos2(card_r.left() + 40.0, card_r.center().y + 7.5),
                                            egui::Align2::LEFT_CENTER,
                                            sub_label,
                                            egui::FontId::proportional(10.0),
                                            if is_selected || is_default_prov { GOLD } else { DIM },
                                        );
                                        if card_resp.clicked() {
                                            switch_to_provider = Some((info.id, has_key));
                                        }
                                    }
                                });
                                if let Some((p_id, had_key)) = switch_to_provider {
                                    let default_m = providers::provider(p_id).default_model.to_string();
                                    let m = {
                                        let e = self.llm.entry_mut(p_id);
                                        if e.model.trim().is_empty() {
                                            e.model = default_m.clone();
                                        }
                                        e.model.clone()
                                    };
                                    // Auto-detect CLI/env token if empty
                                    if !had_key {
                                        if let Some((token, source)) =
                                            providers::try_detect_cli_or_env_token(p_id)
                                        {
                                            self.llm.entry_mut(p_id).api_key = token;
                                            self.toast(
                                                format!("Connexion automatique réussie via {source} ✓"),
                                                false,
                                            );
                                        }
                                    }
                                    self.llm.save();
                                    self.settings_provider = p_id.to_string();
                                    self.settings_model = m;
                                    self.settings_api_key =
                                        self.llm.entry_mut(p_id).api_key.clone();
                                    self.settings_base_url =
                                        self.llm.entry_mut(p_id).base_url.clone();
                                    self.connection_status = None;
                                    self.settings_draft = self.llm.clone();
                                    self.refresh_provider_models(p_id, true);
                                }
                                ui.add_space(12.0);
                                ui.painter().hline(
                                    tabs_rect.x_range(),
                                    ui.cursor().top(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // ── Row 1: Fournisseur & Modèle ─────────────────────────────
                                let selected_prov_id = if self.settings_provider.trim().is_empty() {
                                    self.llm.active.clone()
                                } else {
                                    self.settings_provider.clone()
                                };
                                let selected_prov_info = providers::provider(&selected_prov_id);
                                let selected_model_name = {
                                    let e = self.llm.entry_mut(&selected_prov_id);
                                    if e.model.trim().is_empty() {
                                        selected_prov_info.default_model.to_string()
                                    } else {
                                        e.model.clone()
                                    }
                                };
                                let (r1, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 64.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r1.left(), r1.center().y - 8.0),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("Configured Provider & Model", "Fournisseur & Modèle configuré"),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                if self.llm.active != selected_prov_id {
                                    let def_rect = egui::Rect::from_min_size(
                                        egui::pos2(r1.left(), r1.center().y + 4.0),
                                        egui::vec2(230.0, 20.0),
                                    );
                                    let def_resp = ui
                                        .interact(
                                            def_rect,
                                            egui::Id::new("settings-make-default-prov"),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().text(
                                        egui::pos2(def_rect.left(), def_rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        self.tr(
                                            "★ Set as default for new chats",
                                            "★ Définir par défaut (nouveaux chats)",
                                        ),
                                        theme::semibold(11.0),
                                        if def_resp.hovered() { TEXT } else { GOLD },
                                    );
                                    if def_resp.clicked() {
                                        self.llm.active = selected_prov_id.clone();
                                        self.llm.save();
                                        self.toast(
                                            format!(
                                                "{} défini par défaut pour les nouveaux chats ✓",
                                                selected_prov_info.label
                                            ),
                                            false,
                                        );
                                    }
                                } else {
                                    let detected_ctx = self
                                        .llm
                                        .context_limit_for(&selected_prov_id, &selected_model_name);
                                    let ctx_short = if detected_ctx >= 1_000_000 {
                                        format!("{}M", detected_ctx / 1_000_000)
                                    } else {
                                        format!("{}K", (detected_ctx + 500) / 1_000)
                                    };
                                    ui.painter().text(
                                        egui::pos2(r1.left(), r1.center().y + 12.0),
                                        egui::Align2::LEFT_CENTER,
                                        self.tr(
                                            &format!("✓ Default provider · Context: {ctx_short}"),
                                            &format!("✓ Par défaut · Contexte : {ctx_short}"),
                                        ),
                                        egui::FontId::proportional(11.0),
                                        MUTED,
                                    );
                                }
                                let detected_ctx_all = self
                                    .llm
                                    .context_limit_for(&selected_prov_id, &selected_model_name);
                                let detected_out_all = self
                                    .llm
                                    .output_limit_for(&selected_prov_id, &selected_model_name);
                                let b1 = egui::Rect::from_min_size(
                                    egui::pos2(r1.right() - box_w, r1.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let ctx_hover = match detected_out_all {
                                    Some(out_lim) => self.tr(
                                        &format!(
                                            "Detected context window: {detected_ctx_all} tokens (max output: {out_lim} tokens)"
                                        ),
                                        &format!(
                                            "Limite de contexte détectée : {detected_ctx_all} tokens (sortie max : {out_lim} tokens)"
                                        ),
                                    ),
                                    None => self.tr(
                                        &format!(
                                            "Detected context window: {detected_ctx_all} tokens"
                                        ),
                                        &format!(
                                            "Limite de contexte détectée : {detected_ctx_all} tokens"
                                        ),
                                    ),
                                };
                                let b1_resp = ui
                                    .interact(
                                        b1,
                                        egui::Id::new("settings-row-provider-model"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(ctx_hover);
                                let model_popup_open = self.model_menu_open.is_some();
                                ui.painter().rect_filled(b1, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b1,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if model_popup_open || b1_resp.hovered() {
                                            GOLD
                                        } else {
                                            box_border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                theme::provider_icon(
                                    ui.painter(),
                                    &selected_prov_id,
                                    egui::pos2(b1.left() + 18.0, b1.center().y),
                                    14.0,
                                    theme::provider_brand_color(&selected_prov_id),
                                );
                                let prov_label = selected_prov_info.label;
                                let display_str = format!("{prov_label}  ({selected_model_name})");
                                ui.painter().text(
                                    egui::pos2(b1.left() + 34.0, b1.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    crate::model::truncate(&display_str, 33),
                                    egui::FontId::proportional(13.0),
                                    TEXT,
                                );
                                if b1_resp.clicked() {
                                    if model_popup_open {
                                        self.model_menu_open = None;
                                    } else {
                                        self.model_menu_open = Some(b1.left_bottom());
                                        self.refresh_provider_models(&selected_prov_id, true);
                                    }
                                }
                                ui.painter().hline(
                                    r1.x_range(),
                                    r1.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Popover for selecting Provider & Model
                                if model_popup_open {
                                    let popup_pos = egui::pos2(b1.left(), b1.bottom() + 6.0);
                                    let mut close_popup = false;
                                    let mut trigger_api_refresh = false;
                                    let mut chosen: Option<(String, String)> = None;
                                    let cur_p = selected_prov_id.clone();
                                    let is_fetching = self.fetching_models_for.contains(&cur_p);
                                    let area = egui::Area::new(egui::Id::new("settings-model-popover"))
                                        .order(egui::Order::Foreground)
                                        .fixed_pos(popup_pos)
                                        .show(ui.ctx(), |pui| {
                                            egui::Frame::NONE
                                                .fill(egui::Color32::from_rgb(0x18, 0x18, 0x16))
                                                .stroke(egui::Stroke::new(
                                                    1.0,
                                                    egui::Color32::from_rgb(0x2E, 0x2E, 0x2B),
                                                ))
                                                .corner_radius(12.0)
                                                .inner_margin(egui::Margin::symmetric(12, 12))
                                                .show(pui, |pui| {
                                                    pui.set_width(box_w - 24.0);
                                                    pui.label(
                                                        egui::RichText::new(self.tr(
                                                            "Choose Provider",
                                                            "Choisir le fournisseur",
                                                        ))
                                                        .font(theme::semibold(11.0))
                                                        .color(DIM),
                                                    );
                                                    pui.add_space(6.0);
                                                    pui.horizontal_wrapped(|pui| {
                                                        pui.spacing_mut().item_spacing =
                                                            egui::vec2(6.0, 6.0);
                                                        for info in providers::PROVIDERS {
                                                            let is_p = cur_p == info.id;
                                                            let btn = egui::Button::new(
                                                                egui::RichText::new(info.label)
                                                                    .size(11.5)
                                                                    .color(if is_p {
                                                                        egui::Color32::from_rgb(0x14, 0x14, 0x13)
                                                                    } else {
                                                                        TEXT_SOFT
                                                                    }),
                                                            )
                                                            .fill(if is_p { GOLD } else { box_bg })
                                                            .stroke(egui::Stroke::new(
                                                                1.0,
                                                                if is_p { GOLD } else { box_border },
                                                            ))
                                                            .corner_radius(6.0);
                                                            if pui.add(btn).clicked() {
                                                                let m = {
                                                                    let e = self.llm.entry_mut(info.id);
                                                                    if e.model.trim().is_empty() {
                                                                        info.default_model.to_string()
                                                                    } else {
                                                                        e.model.clone()
                                                                    }
                                                                };
                                                                chosen = Some((info.id.to_string(), m));
                                                            }
                                                        }
                                                    });

                                                    pui.add_space(10.0);
                                                    pui.horizontal(|pui| {
                                                        pui.label(
                                                            egui::RichText::new(self.tr(
                                                                "Available Models (API)",
                                                                "Modèles disponibles (API)",
                                                            ))
                                                            .font(theme::semibold(11.0))
                                                            .color(DIM),
                                                        );
                                                        pui.with_layout(
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |pui| {
                                                                if is_fetching {
                                                                    pui.add(
                                                                        egui::Spinner::new()
                                                                            .size(11.0)
                                                                            .color(GOLD),
                                                                    );
                                                                    pui.ctx().request_repaint_after(
                                                                        Duration::from_millis(80),
                                                                    );
                                                                } else if pui
                                                                    .small_button(
                                                                        egui::RichText::new(self.tr(
                                                                            "↻ Fetch /v1/models",
                                                                            "↻ Actualiser /v1/models",
                                                                        ))
                                                                        .size(10.5)
                                                                        .color(GOLD),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    trigger_api_refresh = true;
                                                                }
                                                            },
                                                        );
                                                    });
                                                    pui.add_space(4.0);
                                                    let cur_m = selected_model_name.clone();
                                                    let avail_models = self.llm.available_models(&cur_p);
                                                    egui::ScrollArea::vertical()
                                                        .id_salt("settings-model-pop-scroll")
                                                        .max_height(220.0)
                                                        .show(pui, |pui| {
                                                            for m in &avail_models {
                                                                let is_m = &cur_m == m;
                                                                let (mr, m_resp) = pui.allocate_exact_size(
                                                                    egui::vec2(box_w - 32.0, 28.0),
                                                                    egui::Sense::click(),
                                                                );
                                                                let m_resp = m_resp.on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                );
                                                                if is_m {
                                                                    pui.painter().rect_filled(
                                                                        mr,
                                                                        6.0,
                                                                        egui::Color32::from_rgb(0x22, 0x22, 0x20),
                                                                    );
                                                                } else if m_resp.hovered() {
                                                                    pui.painter().rect_filled(
                                                                        mr,
                                                                        6.0,
                                                                        egui::Color32::from_rgb(0x1E, 0x1E, 0x1C),
                                                                    );
                                                                }
                                                                pui.painter().text(
                                                                    egui::pos2(mr.left() + 10.0, mr.center().y),
                                                                    egui::Align2::LEFT_CENTER,
                                                                    crate::model::truncate(m, 34),
                                                                    if is_m {
                                                                        theme::semibold(12.0)
                                                                    } else {
                                                                        egui::FontId::proportional(12.0)
                                                                    },
                                                                    if is_m { TEXT } else { TEXT_SOFT },
                                                                );
                                                                if is_m {
                                                                    pui.painter().text(
                                                                        egui::pos2(mr.right() - 10.0, mr.center().y),
                                                                        egui::Align2::RIGHT_CENTER,
                                                                        "✓",
                                                                        egui::FontId::proportional(12.0),
                                                                        GOLD,
                                                                    );
                                                                }
                                                                if m_resp.clicked() {
                                                                    chosen = Some((cur_p.clone(), m.clone()));
                                                                    close_popup = true;
                                                                }
                                                            }
                                                        });

                                                    pui.add_space(8.0);
                                                    pui.label(
                                                        egui::RichText::new(self.tr(
                                                            "Custom Model ID",
                                                            "Identifiant personnalisé",
                                                        ))
                                                        .font(theme::semibold(11.0))
                                                        .color(DIM),
                                                    );
                                                    pui.add_space(4.0);
                                                    let resp = pui.add(
                                                        egui::TextEdit::singleline(
                                                            &mut self.settings_model,
                                                        )
                                                        .desired_width(box_w - 24.0)
                                                        .font(egui::FontId::monospace(12.0)),
                                                    );
                                                    if resp.changed()
                                                        && !self.settings_model.trim().is_empty()
                                                    {
                                                        let m = self.settings_model.trim().to_string();
                                                        self.llm.entry_mut(&cur_p).model = m;
                                                        self.llm.save();
                                                    }
                                                });
                                        });
                                    let menu_rect = area.response.rect;
                                    let click_outside = ui.ctx().input(|i| {
                                        i.pointer.primary_pressed()
                                            && i.pointer.interact_pos().is_some_and(|pos| {
                                                !menu_rect.expand(2.0).contains(pos)
                                                    && !b1.expand(4.0).contains(pos)
                                            })
                                    });
                                    if click_outside
                                        || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                                    {
                                        close_popup = true;
                                    }
                                    if trigger_api_refresh {
                                        self.refresh_provider_models(&cur_p, false);
                                    }
                                    if let Some((p_id, m_name)) = chosen {
                                        let switched_prov = self.settings_provider != p_id;
                                        self.llm.entry_mut(&p_id).model = m_name.clone();
                                        self.llm.save();
                                        self.settings_provider = p_id.clone();
                                        self.settings_model = m_name;
                                        self.settings_api_key =
                                            self.llm.entry_mut(&p_id).api_key.clone();
                                        self.settings_base_url =
                                            self.llm.entry_mut(&p_id).base_url.clone();
                                        if switched_prov {
                                            self.connection_status = None;
                                            self.refresh_provider_models(&p_id, true);
                                        }
                                    }
                                    if close_popup {
                                        self.model_menu_open = None;
                                    }
                                }

                                // ── Row 2: Niveau d'effort par défaut ──────────────────────
                                let (r2, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 64.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r2.left(), r2.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Default effort level",
                                        "Niveau d'effort par défaut",
                                    ),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b2 = egui::Rect::from_min_size(
                                    egui::pos2(r2.right() - box_w, r2.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let b2_resp = ui
                                    .interact(
                                        b2,
                                        egui::Id::new("settings-row-effort"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let effort_popup_open = self.effort_menu_open.is_some();
                                ui.painter().rect_filled(b2, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b2,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if effort_popup_open || b2_resp.hovered() {
                                            GOLD
                                        } else {
                                            box_border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let cur_effort = crate::llm::normalize_reasoning_effort(
                                    &self.prefs.reasoning_effort,
                                );
                                let effort_fr = match cur_effort {
                                    "auto" => self.tr("Auto Router ⚡", "Routeur Auto ⚡"),
                                    "none" => self.tr("Speed", "Speed"),
                                    "low" => self.tr("Low", "Bas"),
                                    "medium" => self.tr("Medium", "Moyen"),
                                    "max" => self.tr("Max", "Max"),
                                    _ => self.tr("High", "Élevé"),
                                };
                                let effort_display = format!(
                                    "{effort_fr}  ({})",
                                    self.tr(
                                        "Auto · Speed · Low · Medium · High · Max",
                                        "Auto · Speed · Bas · Moyen · Élevé · Max",
                                    )
                                );
                                ui.painter().text(
                                    egui::pos2(b2.left() + 14.0, b2.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    effort_display,
                                    egui::FontId::proportional(13.0),
                                    TEXT,
                                );
                                if b2_resp.clicked() {
                                    let next = match cur_effort {
                                        "auto" => "none",
                                        "none" => "low",
                                        "low" => "medium",
                                        "medium" => "high",
                                        "high" => "max",
                                        _ => "auto",
                                    };
                                    self.prefs.reasoning_effort = next.to_string();
                                    self.save_prefs();
                                }
                                ui.painter().hline(
                                    r2.x_range(),
                                    r2.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // ── Row 2b: URL du serveur local (Local & Ollama) ─────────
                                let is_local_prov = providers::is_local_provider(&selected_prov_id);
                                if is_local_prov {
                                    let (r_url, _) = ui.allocate_exact_size(
                                        egui::vec2(content_w, 72.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().text(
                                        egui::pos2(r_url.left(), r_url.center().y - 8.0),
                                        egui::Align2::LEFT_CENTER,
                                        self.tr("Local Server URL", "URL du serveur local"),
                                        theme::semibold(13.5),
                                        TEXT,
                                    );
                                    let url_sub = if selected_prov_id == "local" {
                                        self.tr(
                                            "Any OpenAI-compatible URL (Strata, MashStarAI, llama.cpp, LM Studio, vLLM…)",
                                            "Toute URL locale OpenAI (Strata, MashStarAI, llama.cpp, LM Studio, vLLM…)",
                                        )
                                    } else {
                                        self.tr(
                                            "Custom Ollama URL (default: http://127.0.0.1:11434/v1)",
                                            "URL Ollama perso (défaut : http://127.0.0.1:11434/v1)",
                                        )
                                    };
                                    ui.painter().text(
                                        egui::pos2(r_url.left(), r_url.center().y + 11.0),
                                        egui::Align2::LEFT_CENTER,
                                        url_sub,
                                        egui::FontId::proportional(11.0),
                                        MUTED,
                                    );
                                    let b_url = egui::Rect::from_min_size(
                                        egui::pos2(
                                            r_url.right() - box_w,
                                            r_url.center().y - box_h / 2.0,
                                        ),
                                        egui::vec2(box_w, box_h),
                                    );
                                    ui.painter().rect_filled(b_url, 8.0, box_bg);
                                    ui.painter().rect_stroke(
                                        b_url,
                                        8.0,
                                        egui::Stroke::new(1.0, box_border),
                                        egui::StrokeKind::Inside,
                                    );
                                    let mut url_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(b_url.shrink2(egui::vec2(14.0, 8.0)))
                                            .layout(egui::Layout::left_to_right(
                                                egui::Align::Center,
                                            )),
                                    );
                                    let url_resp = url_ui.add(
                                        egui::TextEdit::singleline(&mut self.settings_base_url)
                                            .frame(egui::Frame::NONE)
                                            .desired_width(box_w - 28.0)
                                            .font(egui::FontId::monospace(12.5))
                                            .text_color(TEXT)
                                            .hint_text(
                                                egui::RichText::new(selected_prov_info.base_url)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(DIM),
                                            ),
                                    );
                                    if url_resp.changed() {
                                        let active_p = selected_prov_id.clone();
                                        self.llm.entry_mut(&active_p).base_url =
                                            self.settings_base_url.trim().to_string();
                                        self.llm.save();
                                        self.settings_draft = self.llm.clone();
                                        self.connection_status = None;
                                    }
                                    let enter_in_url = url_resp.has_focus()
                                        && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                                    if url_resp.lost_focus() || enter_in_url {
                                        let active_p = selected_prov_id.clone();
                                        let norm = providers::normalize_custom_base_url(
                                            &self.settings_base_url,
                                        );
                                        self.settings_base_url = norm.clone();
                                        self.llm.entry_mut(&active_p).base_url = norm;
                                        self.llm.save();
                                        self.settings_draft = self.llm.clone();
                                        self.refresh_provider_models(&active_p, true);
                                    }
                                    ui.painter().hline(
                                        r_url.x_range(),
                                        r_url.bottom(),
                                        egui::Stroke::new(1.0, sep_col),
                                    );
                                }

                                // ── Row 3: Clé API + Connexion Compte / CLI ────────────────
                                let (r3, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 68.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r3.left(), r3.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    if is_local_prov {
                                        self.tr("API Key (optional)", "Clé API (optionnelle)")
                                    } else {
                                        self.tr("API Key / Account", "Clé API & Connexion")
                                    },
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b3 = egui::Rect::from_min_size(
                                    egui::pos2(r3.right() - box_w, r3.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                ui.painter().rect_filled(b3, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b3,
                                    8.0,
                                    egui::Stroke::new(1.0, box_border),
                                    egui::StrokeKind::Inside,
                                );
                                let mut key_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(b3.shrink2(egui::vec2(14.0, 8.0)))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let key_hint = if selected_prov_id == "local" {
                                    "sk-local"
                                } else if selected_prov_id == "ollama" {
                                    "ollama"
                                } else {
                                    "AIzaSy•••••••• / sk-ant-••••••••"
                                };
                                let key_resp = key_ui.add(
                                    egui::TextEdit::singleline(&mut self.settings_api_key)
                                        .frame(egui::Frame::NONE)
                                        .password(!self.settings_show_key && !is_local_prov)
                                        .desired_width(box_w - 28.0)
                                        .font(egui::FontId::monospace(12.5))
                                        .text_color(TEXT)
                                        .hint_text(
                                            egui::RichText::new(key_hint)
                                                .monospace()
                                                .size(12.0)
                                                .color(DIM),
                                        ),
                                );
                                if key_resp.changed() {
                                    let active_p = selected_prov_id.clone();
                                    let trimmed = self.settings_api_key.trim().to_string();
                                    if active_p == "claude"
                                        && providers::looks_like_claude_oauth_code(&trimmed)
                                    {
                                        self.trigger_claude_code_exchange(&trimmed);
                                    } else {
                                        self.llm.entry_mut(&active_p).api_key = trimmed;
                                        self.llm.save();
                                        self.settings_draft = self.llm.clone();
                                    }
                                }
                                if key_resp.lost_focus() && !self.settings_api_key.trim().is_empty() {
                                    let active_p = selected_prov_id.clone();
                                    let trimmed = self.settings_api_key.trim().to_string();
                                    if active_p == "claude"
                                        && providers::looks_like_claude_oauth_code(&trimmed)
                                    {
                                        self.trigger_claude_code_exchange(&trimmed);
                                    } else {
                                        self.refresh_provider_models(&active_p, true);
                                    }
                                }

                                // 1-click Account OAuth Sign-in, Direct API Key Console, CLI Auto-Import & API Model Fetch buttons
                                // (or local Test Connection / Health / Env Detect / Model Fetch for `"local"`)
                                let active_p = selected_prov_id.clone();
                                let (auth_url, auth_label_fr) =
                                    providers::provider_auth_url(&active_p);
                                let (api_key_url, api_key_label_fr) =
                                    providers::provider_api_key_url(&active_p);
                                let is_oauth_waiting =
                                    self.oauth_in_progress_for.as_deref() == Some(active_p.as_str());
                                let action_w = ((content_w - 24.0) / 4.0).max(105.0);
                                let brand_col = theme::provider_brand_color(&active_p);
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                    if active_p == "local" {
                                        let effective_url = self.llm.base_url_for("local");

                                        // 1. Open local /health URL in browser
                                        let health_url =
                                            providers::local_health_url(&effective_url);
                                        let (hlth_r, hlth_resp) = ui.allocate_exact_size(
                                            egui::vec2(action_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let hlth_resp = hlth_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(&health_url);
                                        ui.painter().rect_filled(
                                            hlth_r,
                                            7.0,
                                            if hlth_resp.hovered() {
                                                egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            hlth_r,
                                            7.0,
                                            egui::Stroke::new(
                                                1.0,
                                                if hlth_resp.hovered() { GOLD } else { box_border },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        theme::provider_icon(
                                            ui.painter(),
                                            "local",
                                            egui::pos2(hlth_r.left() + 14.0, hlth_r.center().y),
                                            12.0,
                                            brand_col,
                                        );
                                        ui.painter().text(
                                            egui::pos2(hlth_r.left() + 26.0, hlth_r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Open /health", "Ouvrir /health"),
                                            theme::semibold(11.0),
                                            TEXT,
                                        );
                                        theme::external_link_icon(
                                            ui.painter(),
                                            egui::pos2(hlth_r.right() - 12.0, hlth_r.center().y),
                                            10.5,
                                            GOLD,
                                        );
                                        if hlth_resp.clicked() {
                                            providers::open_browser_url(&health_url);
                                        }

                                        // 3. Detect Local Env (LOCAL_BASE_URL / OPENAI_BASE_URL / ANTHROPIC_BASE_URL / LOCAL_API_KEY)
                                        let (env_r, env_resp) = ui.allocate_exact_size(
                                            egui::vec2(action_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let env_resp = env_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(self.tr(
                                                "Detect LOCAL_BASE_URL, local OPENAI_BASE_URL / ANTHROPIC_BASE_URL, and LOCAL_API_KEY from environment",
                                                "Détecter LOCAL_BASE_URL, OPENAI_BASE_URL / ANTHROPIC_BASE_URL local et LOCAL_API_KEY",
                                            ));
                                        ui.painter().rect_filled(
                                            env_r,
                                            7.0,
                                            if env_resp.hovered() {
                                                egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            env_r,
                                            7.0,
                                            egui::Stroke::new(
                                                1.0,
                                                if env_resp.hovered() { GOLD } else { box_border },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        theme::terminal(
                                            ui.painter(),
                                            egui::pos2(env_r.left() + 14.0, env_r.center().y),
                                            11.5,
                                            TEXT_SOFT,
                                        );
                                        ui.painter().text(
                                            egui::pos2(env_r.left() + 26.0, env_r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Detect Env", "Détecter Env"),
                                            egui::FontId::proportional(11.0),
                                            TEXT_SOFT,
                                        );
                                        if env_resp.clicked() {
                                            let mut imported = Vec::new();
                                            if let Some((url, src)) =
                                                providers::try_detect_local_env_base_url()
                                            {
                                                self.settings_base_url = url.clone();
                                                self.llm.entry_mut("local").base_url = url;
                                                imported.push(src);
                                            }
                                            if let Some((token, src)) =
                                                providers::try_detect_cli_or_env_token("local")
                                            {
                                                self.settings_api_key = token.clone();
                                                self.llm.entry_mut("local").api_key = token;
                                                imported.push(src);
                                            }
                                            if !imported.is_empty() {
                                                self.llm.save();
                                                self.settings_draft = self.llm.clone();
                                                self.toast(
                                                    format!(
                                                        "Configuration importée ({}) ✓",
                                                        imported.join(", ")
                                                    ),
                                                    false,
                                                );
                                                self.refresh_provider_models("local", false);
                                            } else {
                                                self.toast(
                                                    self.tr(
                                                        "No local env vars found (LOCAL_BASE_URL / OPENAI_BASE_URL / LOCAL_API_KEY).",
                                                        "Aucune variable locale détectée (LOCAL_BASE_URL / OPENAI_BASE_URL / LOCAL_API_KEY).",
                                                    ),
                                                    false,
                                                );
                                            }
                                        }
                                    } else {
                                        // Web Account OAuth Sign-in button
                                        let (btn_r, btn_resp) = ui.allocate_exact_size(
                                            egui::vec2(action_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let btn_resp = btn_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(auth_url);
                                        ui.painter().rect_filled(
                                            btn_r,
                                            7.0,
                                            if btn_resp.hovered() || is_oauth_waiting {
                                                egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            btn_r,
                                            7.0,
                                            egui::Stroke::new(
                                                1.0,
                                                if btn_resp.hovered() || is_oauth_waiting {
                                                    GOLD
                                                } else {
                                                    box_border
                                                },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        theme::provider_icon(
                                            ui.painter(),
                                            &active_p,
                                            egui::pos2(btn_r.left() + 14.0, btn_r.center().y),
                                            12.0,
                                            brand_col,
                                        );
                                        let btn_text = if is_oauth_waiting {
                                            self.tr(
                                                "OAuth Sign-in…",
                                                "OAuth en cours…",
                                            )
                                        } else {
                                            auth_label_fr.to_string()
                                        };
                                        ui.painter().text(
                                            egui::pos2(btn_r.left() + 26.0, btn_r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            crate::model::truncate(&btn_text, 20),
                                            theme::semibold(11.0),
                                            if is_oauth_waiting { GOLD } else { TEXT },
                                        );
                                        theme::external_link_icon(
                                            ui.painter(),
                                            egui::pos2(btn_r.right() - 12.0, btn_r.center().y),
                                            10.5,
                                            GOLD,
                                        );
                                        if btn_resp.clicked() {
                                            self.trigger_provider_oauth(&active_p);
                                        }

                                        // Direct API Key Console link button
                                        let (key_r, key_btn_resp) = ui.allocate_exact_size(
                                            egui::vec2(action_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let key_btn_resp = key_btn_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(api_key_url);
                                        ui.painter().rect_filled(
                                            key_r,
                                            7.0,
                                            if key_btn_resp.hovered() {
                                                egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            key_r,
                                            7.0,
                                            egui::Stroke::new(
                                                1.0,
                                                if key_btn_resp.hovered() { GOLD } else { box_border },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        theme::provider_icon(
                                            ui.painter(),
                                            &active_p,
                                            egui::pos2(key_r.left() + 14.0, key_r.center().y),
                                            12.0,
                                            brand_col,
                                        );
                                        ui.painter().text(
                                            egui::pos2(key_r.left() + 26.0, key_r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            crate::model::truncate(api_key_label_fr, 20),
                                            theme::semibold(11.0),
                                            TEXT,
                                        );
                                        theme::external_link_icon(
                                            ui.painter(),
                                            egui::pos2(key_r.right() - 12.0, key_r.center().y),
                                            10.5,
                                            GOLD,
                                        );
                                        if key_btn_resp.clicked() {
                                            providers::open_browser_url(api_key_url);
                                        }

                                        // Auto-detect from local CLI (~/.claude, ~/.gemini, ~/.codex) or Env
                                        let (cli_r, cli_resp) = ui.allocate_exact_size(
                                            egui::vec2(action_w, 34.0),
                                            egui::Sense::click(),
                                        );
                                        let cli_resp = cli_resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(self.tr(
                                                "Auto-import credentials from Claude Code (~/.claude), Gemini CLI (~/.gemini), Codex (~/.codex), or environment variables",
                                                "Importer automatiquement depuis Claude Code (~/.claude), Gemini CLI (~/.gemini), Codex (~/.codex) ou les variables d'environnement",
                                            ));
                                        ui.painter().rect_filled(
                                            cli_r,
                                            7.0,
                                            if cli_resp.hovered() {
                                                egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                            } else {
                                                box_bg
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            cli_r,
                                            7.0,
                                            egui::Stroke::new(
                                                1.0,
                                                if cli_resp.hovered() { GOLD } else { box_border },
                                            ),
                                            egui::StrokeKind::Inside,
                                        );
                                        theme::terminal(
                                            ui.painter(),
                                            egui::pos2(cli_r.left() + 14.0, cli_r.center().y),
                                            11.5,
                                            TEXT_SOFT,
                                        );
                                        ui.painter().text(
                                            egui::pos2(cli_r.left() + 26.0, cli_r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            self.tr("Detect CLI / Env", "Détecter CLI / Env"),
                                            egui::FontId::proportional(11.0),
                                            TEXT_SOFT,
                                        );
                                        if cli_resp.clicked() {
                                            if let Some((token, source)) =
                                                providers::try_detect_cli_or_env_token(&active_p)
                                            {
                                                self.settings_api_key = token.clone();
                                                self.llm.entry_mut(&active_p).api_key = token;
                                                self.llm.save();
                                                self.settings_draft = self.llm.clone();
                                                self.toast(
                                                    format!("Clé importée depuis {source} ✓"),
                                                    false,
                                                );
                                                self.refresh_provider_models(&active_p, false);
                                            } else {
                                                providers::open_browser_url(api_key_url);
                                            }
                                        }
                                    }

                                    // Test connection button (available for ALL providers)
                                    let is_testing = self.testing_connection;
                                    let (test_r, test_resp) = ui.allocate_exact_size(
                                        egui::vec2(action_w, 34.0),
                                        egui::Sense::click(),
                                    );
                                    let test_resp = test_resp
                                        .on_hover_cursor(if is_testing {
                                            egui::CursorIcon::Progress
                                        } else {
                                            egui::CursorIcon::PointingHand
                                        })
                                        .on_hover_text(self.tr(
                                            "Verify API credentials and connectivity for this provider",
                                            "Vérifier la connexion et les identifiants API pour ce fournisseur",
                                        ));
                                    ui.painter().rect_filled(
                                        test_r,
                                        7.0,
                                        if test_resp.hovered() || is_testing {
                                            egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                        } else {
                                            box_bg
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        test_r,
                                        7.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if test_resp.hovered() || is_testing {
                                                GOLD
                                            } else {
                                                box_border
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::provider_icon(
                                        ui.painter(),
                                        &active_p,
                                        egui::pos2(test_r.left() + 14.0, test_r.center().y),
                                        12.0,
                                        brand_col,
                                    );
                                    ui.painter().text(
                                        egui::pos2(test_r.left() + 26.0, test_r.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        if is_testing {
                                            self.tr("Testing…", "Test en cours…")
                                        } else {
                                            self.tr("Test Connection", "Tester connexion")
                                        },
                                        theme::semibold(11.0),
                                        if is_testing { GOLD } else { TEXT },
                                    );
                                    if test_resp.clicked() && !is_testing {
                                        self.trigger_connection_test(&active_p);
                                    }

                                    // Fetch live models via API (/v1/models or /v1beta/models)
                                    let is_fetching_api = self.fetching_models_for.contains(&active_p);
                                    let (api_r, api_resp) = ui.allocate_exact_size(
                                        egui::vec2(action_w, 34.0),
                                        egui::Sense::click(),
                                    );
                                    let api_resp = api_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(self.tr(
                                            "Fetch live models from the provider's /v1/models API endpoint",
                                            "Récupérer la liste des modèles en direct via l'API (/v1/models ou /v1beta/models)",
                                        ));
                                    ui.painter().rect_filled(
                                        api_r,
                                        7.0,
                                        if api_resp.hovered() {
                                            egui::Color32::from_rgb(0x25, 0x23, 0x20)
                                        } else {
                                            box_bg
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        api_r,
                                        7.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if api_resp.hovered() || is_fetching_api {
                                                GOLD
                                            } else {
                                                box_border
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::refresh_icon(
                                        ui.painter(),
                                        egui::Rect::from_center_size(
                                            egui::pos2(api_r.left() + 14.0, api_r.center().y),
                                            egui::vec2(11.5, 11.5),
                                        ),
                                        GOLD,
                                    );
                                    ui.painter().text(
                                        egui::pos2(api_r.left() + 26.0, api_r.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        if is_fetching_api {
                                            self.tr("Fetching…", "Récupération…")
                                        } else {
                                            self.tr(
                                                "Fetch Models (API)",
                                                "Modèles (API)",
                                            )
                                        },
                                        theme::semibold(11.0),
                                        GOLD,
                                    );
                                    if api_resp.clicked() && !is_fetching_api {
                                        self.refresh_provider_models(&active_p, false);
                                    }
                                });
                                if self.testing_connection {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(13.0).color(GOLD));
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Testing connection…",
                                                "Test de connexion en cours…",
                                            ))
                                            .size(11.5)
                                            .color(GOLD),
                                        );
                                    });
                                } else if let Some((ok, ref msg)) = self.connection_status {
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(msg)
                                            .size(11.5)
                                            .color(if ok { SUCCESS } else { RED }),
                                    );
                                }
                            }
                            1 => {
                                // ── Onglet GitHub (même structure sobre à 3 lignes) ─────────
                                // Row 1: Jeton d'accès personnel (PAT)
                                let (r1, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 68.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r1.left(), r1.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Personal Access Token (PAT)",
                                        "Jeton d'accès personnel (PAT)",
                                    ),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b1 = egui::Rect::from_min_size(
                                    egui::pos2(r1.right() - box_w, r1.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                ui.painter().rect_filled(b1, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b1,
                                    8.0,
                                    egui::Stroke::new(1.0, box_border),
                                    egui::StrokeKind::Inside,
                                );
                                let mut pat_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(b1.shrink2(egui::vec2(14.0, 8.0)))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let pat_resp = pat_ui.add(
                                    egui::TextEdit::singleline(&mut self.github_token_input)
                                        .frame(egui::Frame::NONE)
                                        .password(true)
                                        .desired_width(box_w - 28.0)
                                        .font(egui::FontId::monospace(12.5))
                                        .text_color(TEXT)
                                        .hint_text(
                                            egui::RichText::new("ghp_••••••••••••••••••••")
                                                .monospace()
                                                .size(12.5)
                                                .color(DIM),
                                        ),
                                );
                                if pat_resp.changed() {
                                    self.github.token = self.github_token_input.trim().to_string();
                                    self.github.enabled = !self.github.token.is_empty();
                                    let _ = crate::github::save_settings(&self.github);
                                }
                                ui.painter().hline(
                                    r1.x_range(),
                                    r1.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Row 2: Jeton Organisation (optionnel)
                                let (r2, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 76.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r2.left(), r2.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Organization Token (optional)",
                                        "Jeton Organisation (optionnel)",
                                    ),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b2 = egui::Rect::from_min_size(
                                    egui::pos2(r2.right() - box_w, r2.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                ui.painter().rect_filled(b2, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b2,
                                    8.0,
                                    egui::Stroke::new(1.0, box_border),
                                    egui::StrokeKind::Inside,
                                );
                                let mut org_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(b2.shrink2(egui::vec2(14.0, 8.0)))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let org_resp = org_ui.add(
                                    egui::TextEdit::singleline(&mut self.github_org_token_input)
                                        .frame(egui::Frame::NONE)
                                        .password(true)
                                        .desired_width(box_w - 28.0)
                                        .font(egui::FontId::monospace(12.5))
                                        .text_color(TEXT)
                                        .hint_text(
                                            egui::RichText::new("github_pat_•••••••••••••")
                                                .monospace()
                                                .size(12.5)
                                                .color(DIM),
                                        ),
                                );
                                if org_resp.changed() {
                                    self.github.org_token =
                                        self.github_org_token_input.trim().to_string();
                                    self.github.org_enabled = !self.github.org_token.is_empty();
                                    let _ = crate::github::save_settings(&self.github);
                                }
                                ui.painter().hline(
                                    r2.x_range(),
                                    r2.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Row 3: Dépôts GitHub synchronisés
                                let (r3, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 76.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r3.left(), r3.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("GitHub Repositories", "Dépôts GitHub synchronisés"),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b3 = egui::Rect::from_min_size(
                                    egui::pos2(r3.right() - box_w, r3.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let b3_resp = ui
                                    .interact(
                                        b3,
                                        egui::Id::new("settings-gh-sync"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(b3, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b3,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if b3_resp.hovered() { GOLD } else { box_border },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let repo_status = if self.github_busy {
                                    self.tr("Syncing repositories…", "Synchronisation en cours…")
                                } else if !self.github_remotes.is_empty() {
                                    format!(
                                        "✓ {} {}  (Actualiser ↻)",
                                        self.github_remotes.len(),
                                        self.tr("repositories", "dépôts")
                                    )
                                } else {
                                    self.tr(
                                        "Sync my GitHub repositories  ↻",
                                        "Synchroniser mes dépôts GitHub  ↻",
                                    )
                                };
                                ui.painter().text(
                                    egui::pos2(b3.left() + 14.0, b3.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    repo_status,
                                    egui::FontId::proportional(13.0),
                                    TEXT,
                                );
                                if b3_resp.clicked() {
                                    self.ensure_github_repos_loaded(true);
                                }
                            }
                            _ => {
                                // ── Onglet Apparence (même structure sobre à 3 lignes) ─────
                                // Row 1: Thème de couleurs
                                let (r1, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 68.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r1.left(), r1.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("Color Theme", "Thème de couleurs"),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b1 = egui::Rect::from_min_size(
                                    egui::pos2(r1.right() - box_w, r1.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                ui.painter().rect_filled(b1, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b1,
                                    8.0,
                                    egui::Stroke::new(1.0, box_border),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    egui::pos2(b1.left() + 14.0, b1.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    "Pierre chaude  (#141413 · #D97757)",
                                    egui::FontId::proportional(13.0),
                                    TEXT,
                                );
                                ui.painter().hline(
                                    r1.x_range(),
                                    r1.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Row 2: Langue de l'interface
                                let (r2, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 76.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r2.left(), r2.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("Interface Language", "Langue de l'interface"),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b2 = egui::Rect::from_min_size(
                                    egui::pos2(r2.right() - box_w, r2.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let b2_resp = ui
                                    .interact(
                                        b2,
                                        egui::Id::new("settings-row-lang"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(b2, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b2,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if b2_resp.hovered() { GOLD } else { box_border },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let is_en = self.prefs.language == "en";
                                let lang_txt = if is_en {
                                    "English  (Français · English)"
                                } else {
                                    "Français  (Français · English)"
                                };
                                ui.painter().text(
                                    egui::pos2(b2.left() + 14.0, b2.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    lang_txt,
                                    egui::FontId::proportional(13.0),
                                    TEXT,
                                );
                                if b2_resp.clicked() {
                                    let next_lang = if is_en { "fr" } else { "en" };
                                    self.prefs.language = next_lang.to_string();
                                    self.i18n.set_preference(next_lang);
                                    self.save_prefs();
                                }
                                ui.painter().hline(
                                    r2.x_range(),
                                    r2.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Row 3: Version & Mises à jour
                                let (r3, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 76.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r3.left(), r3.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr("Version & Updates", "Version & Mises à jour"),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                let b3 = egui::Rect::from_min_size(
                                    egui::pos2(r3.right() - box_w, r3.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let b3_resp = ui
                                    .interact(
                                        b3,
                                        egui::Id::new("settings-row-updater"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(b3, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b3,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if b3_resp.hovered() { GOLD } else { box_border },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let has_avail = self
                                    .updater_last_check
                                    .as_ref()
                                    .is_some_and(|i| i.update_available);
                                let ver_label = if self.updater_installing {
                                    self.tr("Installing update…", "Installation en cours…")
                                } else if self.updater_checking {
                                    self.tr("Checking updates…", "Vérification en cours…")
                                } else if let Some(info) = self
                                    .updater_last_check
                                    .as_ref()
                                    .filter(|i| i.update_available)
                                {
                                    format!(
                                        "⬆ v{} {}  ·  {}",
                                        info.remote_version,
                                        self.tr("available", "disponible"),
                                        self.tr("Install now", "Installer")
                                    )
                                } else {
                                    format!(
                                        "MashFlow v{}  ·  {}",
                                        env!("CARGO_PKG_VERSION"),
                                        self.tr("Up to date · Check ↻", "À jour · Vérifier ↻")
                                    )
                                };
                                ui.painter().text(
                                    egui::pos2(b3.left() + 14.0, b3.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    ver_label,
                                    if has_avail {
                                        theme::semibold(13.0)
                                    } else {
                                        egui::FontId::proportional(13.0)
                                    },
                                    if has_avail { GOLD } else { TEXT },
                                );
                                if b3_resp.clicked()
                                    && !self.updater_checking
                                    && !self.updater_installing
                                {
                                    if has_avail {
                                        self.trigger_apply_update();
                                    } else {
                                        self.trigger_update_check(true);
                                    }
                                }
                                ui.painter().hline(
                                    r3.x_range(),
                                    r3.bottom(),
                                    egui::Stroke::new(1.0, sep_col),
                                );

                                // Row 4: Mascotte Flowy (en bas à droite) — anti-kick jeu
                                let (r4, _) = ui.allocate_exact_size(
                                    egui::vec2(content_w, 76.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().text(
                                    egui::pos2(r4.left(), r4.center().y - 8.0),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Flowy Mascot (bottom-right)",
                                        "Mascotte Flowy (en bas à droite)",
                                    ),
                                    theme::semibold(13.5),
                                    TEXT,
                                );
                                ui.painter().text(
                                    egui::pos2(r4.left(), r4.center().y + 11.0),
                                    egui::Align2::LEFT_CENTER,
                                    self.tr(
                                        "Disable while gaming if the overlay triggers anti-cheat kicks",
                                        "Désactiver en jeu si l'overlay provoque un kick anti-cheat",
                                    ),
                                    egui::FontId::proportional(11.5),
                                    MUTED,
                                );
                                let b4 = egui::Rect::from_min_size(
                                    egui::pos2(r4.right() - box_w, r4.center().y - box_h / 2.0),
                                    egui::vec2(box_w, box_h),
                                );
                                let b4_resp = ui
                                    .interact(
                                        b4,
                                        egui::Id::new("settings-row-flowy-mascot"),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(b4, 8.0, box_bg);
                                ui.painter().rect_stroke(
                                    b4,
                                    8.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if b4_resp.hovered() { GOLD } else { box_border },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let flowy_on = self.prefs.flowy_enabled;
                                let flowy_label = if flowy_on {
                                    self.tr(
                                        "Enabled  (Enabled · Disabled)",
                                        "Activée  (Activée · Désactivée)",
                                    )
                                } else {
                                    self.tr(
                                        "Disabled — Game Mode  (Enabled · Disabled)",
                                        "Désactivée — Mode Jeu  (Activée · Désactivée)",
                                    )
                                };
                                ui.painter().text(
                                    egui::pos2(b4.left() + 14.0, b4.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    flowy_label,
                                    egui::FontId::proportional(13.0),
                                    if flowy_on { TEXT } else { MUTED },
                                );
                                if b4_resp.clicked() {
                                    self.prefs.flowy_enabled = !self.prefs.flowy_enabled;
                                    self.show_3d_mascot = self.prefs.flowy_enabled;
                                    if !self.show_3d_mascot {
                                        self.flowy.hide();
                                    }
                                    self.save_prefs();
                                }
                            }
                        }

                        ui.add_space(40.0);
                    });
                });
            });
    }
}
