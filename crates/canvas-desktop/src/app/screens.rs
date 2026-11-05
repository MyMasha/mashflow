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

    pub(super) fn draw_history(&mut self, ui: &mut egui::Ui) {
        let title = self.tr("Conversation History", "Historique des conversations");
        let body = self.page_header(ui, &title);
        let mut body_ui = self.page_body(ui, body);
        let width = (body_ui.available_width() - 80.0).min(820.0).max(320.0);
        let padding = ((body_ui.available_width() - width) / 2.0).max(0.0);
        let mut open_id: Option<String> = None;
        let mut pin_id: Option<String> = None;
        let mut archive_item: Option<(String, String, bool)> = None;
        let mut delete_item: Option<(String, String)> = None;
        let mut move_item: Option<(String, Option<String>)> = None;

        egui::ScrollArea::vertical()
            .id_salt("history-scroll")
            .show(&mut body_ui, |ui| {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.add_space(padding);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(14.0)
                            .show(ui, |ui| {
                                ui.set_width(width - 28.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let search_hint = self.tr(
                                        "Search conversations by title or folder...",
                                        "Rechercher par titre ou dossier...",
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.history_query)
                                            .desired_width(280.0)
                                            .hint_text(search_hint),
                                    );
                                    let selected_proj_label = if self.history_project_filter.is_empty() {
                                        self.tr("All projects", "Tous les projets")
                                    } else if self.history_project_filter == "__unassigned" {
                                        self.tr("Unassigned", "Sans projet")
                                    } else {
                                        crate::model::workspace_label(&self.history_project_filter)
                                    };
                                    egui::ComboBox::from_id_salt("history-proj-filter")
                                        .width(180.0)
                                        .selected_text(selected_proj_label)
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    self.history_project_filter.is_empty(),
                                                    self.tr("All projects", "Tous les projets"),
                                                )
                                                .clicked()
                                            {
                                                self.history_project_filter.clear();
                                            }
                                            if ui
                                                .selectable_label(
                                                    self.history_project_filter == "__unassigned",
                                                    self.tr("Unassigned", "Sans projet"),
                                                )
                                                .clicked()
                                            {
                                                self.history_project_filter = "__unassigned".into();
                                            }
                                            for ws in &self.workspaces {
                                                if ui
                                                    .selectable_label(
                                                        self.history_project_filter.eq_ignore_ascii_case(&ws.path),
                                                        &ws.name,
                                                    )
                                                    .clicked()
                                                {
                                                    self.history_project_filter = ws.path.clone();
                                                }
                                            }
                                        });
                                    for (code, label) in [
                                        ("all", self.tr("All", "Tout")),
                                        ("active", self.tr("Active", "Actives")),
                                        ("pinned", self.tr("Pinned", "Epinglees")),
                                        ("archived", self.tr("Archived", "Archivees")),
                                    ] {
                                        let active = self.history_status_filter == code;
                                        if ui.selectable_label(active, label).clicked() {
                                            self.history_status_filter = code.to_string();
                                        }
                                    }
                                });
                            });

                        ui.add_space(14.0);
                        let q = self.history_query.trim().to_lowercase();
                        let mut filtered: Vec<Conversation> = self
                            .conversations
                            .iter()
                            .filter(|c| {
                                let is_archived = self.prefs.archived.iter().any(|a| a == &c.id);
                                let is_pinned = self.prefs.pinned.iter().any(|p| p == &c.id);
                                match self.history_status_filter.as_str() {
                                    "active" if is_archived => return false,
                                    "pinned" if !is_pinned => return false,
                                    "archived" if !is_archived => return false,
                                    _ => {}
                                }
                                if !self.history_project_filter.is_empty() {
                                    if self.history_project_filter == "__unassigned" {
                                        if c.normalized_workspace().is_some() {
                                            return false;
                                        }
                                    } else {
                                        let matches_proj = c
                                            .normalized_workspace()
                                            .map(|w| w.eq_ignore_ascii_case(&self.history_project_filter))
                                            .unwrap_or(false);
                                        if !matches_proj {
                                            return false;
                                        }
                                    }
                                }
                                if !q.is_empty() {
                                    let in_title = c.title.to_lowercase().contains(&q);
                                    let in_ws = c
                                        .normalized_workspace()
                                        .map(|w| w.to_lowercase().contains(&q))
                                        .unwrap_or(false);
                                    if !in_title && !in_ws {
                                        return false;
                                    }
                                }
                                true
                            })
                            .cloned()
                            .collect();
                        filtered.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

                        if filtered.is_empty() {
                            ui.add_space(24.0);
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "No conversations match your filters.",
                                    "Aucune conversation ne correspond aux filtres.",
                                ))
                                .size(13.0)
                                .color(MUTED),
                            );
                        }

                        for conv in filtered {
                            let is_archived = self.prefs.archived.iter().any(|a| a == &conv.id);
                            let is_pinned = self.prefs.pinned.iter().any(|p| p == &conv.id);
                            let proj_label = conv
                                .normalized_workspace()
                                .map(|w| crate::model::workspace_label(&w))
                                .unwrap_or_else(|| self.tr("Conversations", "Conversations"));
                            ui.add_space(6.0);
                            egui::Frame::NONE
                                .fill(SURFACE)
                                .stroke(egui::Stroke::new(1.0, BORDER))
                                .corner_radius(8.0)
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.set_width(width - 24.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let (dot_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(12.0, 18.0),
                                            egui::Sense::hover(),
                                        );
                                        draw_status_dot(
                                            ui.painter(),
                                            dot_rect.center(),
                                            conv.status_dot(),
                                            conv.sandbox_status.as_deref(),
                                        );
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(&conv.title)
                                                        .font(theme::semibold(13.5))
                                                        .color(TEXT),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            open_id = Some(conv.id.clone());
                                        }
                                        egui::Frame::NONE
                                            .fill(SURFACE_RAISED)
                                            .corner_radius(4.0)
                                            .inner_margin(egui::Margin::symmetric(6, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!("📁 {proj_label}"))
                                                        .size(11.0)
                                                        .color(TEXT_SOFT),
                                                );
                                            });
                                        let rel = relative_time(&conv.updated_at);
                                        if !rel.is_empty() {
                                            ui.label(egui::RichText::new(rel).size(11.0).color(DIM));
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                if ui
                                                    .button(self.tr("Delete", "Supprimer"))
                                                    .clicked()
                                                {
                                                    delete_item =
                                                        Some((conv.id.clone(), conv.title.clone()));
                                                }
                                                if ui
                                                    .button(if is_archived {
                                                        self.tr("Unarchive", "Desarchiver")
                                                    } else {
                                                        self.tr("Archive", "Archiver")
                                                    })
                                                    .clicked()
                                                {
                                                    archive_item = Some((
                                                        conv.id.clone(),
                                                        conv.title.clone(),
                                                        is_archived,
                                                    ));
                                                }
                                                if ui
                                                    .button(if is_pinned {
                                                        self.tr("Unpin", "Desepingler")
                                                    } else {
                                                        self.tr("Pin", "Epingler")
                                                    })
                                                    .clicked()
                                                {
                                                    pin_id = Some(conv.id.clone());
                                                }
                                                egui::ComboBox::from_id_salt((
                                                    "hist-move",
                                                    conv.id.clone(),
                                                ))
                                                .width(120.0)
                                                .selected_text(self.tr("Move to...", "Deplacer..."))
                                                .show_ui(ui, |ui| {
                                                    if ui
                                                        .selectable_label(
                                                            conv.normalized_workspace().is_none(),
                                                            self.tr("No project", "Sans projet"),
                                                        )
                                                        .clicked()
                                                    {
                                                        move_item = Some((conv.id.clone(), None));
                                                    }
                                                    for ws in &self.workspaces {
                                                        let current = conv
                                                            .normalized_workspace()
                                                            .map(|w| w.eq_ignore_ascii_case(&ws.path))
                                                            .unwrap_or(false);
                                                        if ui
                                                            .selectable_label(current, &ws.name)
                                                            .clicked()
                                                        {
                                                            move_item = Some((
                                                                conv.id.clone(),
                                                                Some(ws.path.clone()),
                                                            ));
                                                        }
                                                    }
                                                });
                                                if ui.button(self.tr("Open", "Ouvrir")).clicked() {
                                                    open_id = Some(conv.id.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                        ui.add_space(24.0);
                    });
                });
            });

        if let Some(id) = open_id {
            self.show_conversation(id);
        }
        if let Some(id) = pin_id {
            self.toggle_pin(id);
        }
        if let Some((id, title, is_archived)) = archive_item {
            if is_archived {
                self.prefs.archived.retain(|a| a != &id);
                self.save_prefs();
            } else {
                self.confirm = Some(ConfirmKind::Archive { id, title });
            }
        }
        if let Some((id, title)) = delete_item {
            self.confirm = Some(ConfirmKind::Delete { id, title });
        }
        if let Some((id, ws)) = move_item {
            self.move_conversation_to_project(id, ws);
        }
    }

    pub(super) fn draw_customize(&mut self, ui: &mut egui::Ui) {
        let body = self.page_header(ui, &self.tr("Customizations", "Personnalisations"));
        let mut body_ui = self.page_body(ui, body);
        let width = (body_ui.available_width() - 64.0).min(860.0).max(320.0);
        let padding = ((body_ui.available_width() - width) / 2.0).max(0.0);
        let card_inner_w = (width - 36.0).max(240.0);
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

        egui::ScrollArea::vertical()
            .id_salt("customize-scroll")
            .auto_shrink([false, false])
            .show(&mut body_ui, |ui| {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.add_space(padding);
                    ui.vertical(|ui| {
                        ui.set_max_width(width);

                        // ── Active AI Model & Hot-Reload Status Banner ──
                        egui::Frame::NONE
                            .fill(egui::Color32::from_rgb(0x14, 0x16, 0x14))
                            .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                            .corner_radius(10.0)
                            .inner_margin(14.0)
                            .show(ui, |ui| {
                                ui.set_max_width(card_inner_w);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let active_provider_label = self.llm.info().label;
                                    let active_model_name = self.llm.model();
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "🤖 {} : {} ({})",
                                            self.tr("Active AI", "IA Active"),
                                            active_provider_label,
                                            active_model_name
                                        ))
                                        .font(theme::semibold(13.5))
                                        .color(GOLD),
                                    );
                                    if self.llm.active != "deepseek" {
                                        if ui
                                            .small_button(
                                                egui::RichText::new(self.tr(
                                                    "⚡ Switch to DeepSeek",
                                                    "⚡ Basculer sur DeepSeek",
                                                ))
                                                .color(GREEN),
                                            )
                                            .clicked()
                                        {
                                            self.llm.active = "deepseek".to_string();
                                            if self.llm.entry_mut("deepseek").model.trim().is_empty()
                                            {
                                                self.llm.entry_mut("deepseek").model =
                                                    "deepseek-chat".to_string();
                                            }
                                            self.llm.save();
                                            self.sync_active_model_to_conversation();
                                            self.toast(
                                                self.tr(
                                                    "Active provider switched to DeepSeek.",
                                                    "Modèle actif basculé sur DeepSeek.",
                                                ),
                                                false,
                                            );
                                        }
                                    } else {
                                        for ds_m in ["deepseek-chat", "deepseek-reasoner"] {
                                            let is_cur = active_model_name == ds_m;
                                            if ui
                                                .selectable_label(
                                                    is_cur,
                                                    egui::RichText::new(ds_m)
                                                        .size(11.0)
                                                        .monospace(),
                                                )
                                                .clicked()
                                            {
                                                self.llm.entry_mut("deepseek").model =
                                                    ds_m.to_string();
                                                self.llm.save();
                                                self.sync_active_model_to_conversation();
                                            }
                                        }
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "— All enabled Skills, MCP Servers, and Plugins below are injected live into your active model.",
                                            "— Tous les Skills, Serveurs MCP et Plugins activés ci-dessous sont injectés à chaud dans votre IA.",
                                        ))
                                        .size(12.0)
                                        .color(TEXT_SOFT),
                                    );
                                });
                            });
                        ui.add_space(14.0);

                        // ── SECTION 1: Compétences (Skills) + Import GitHub / Dossier (Claude / Codex / Gemini) ──
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(12.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_max_width(card_inner_w);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Skills (Claude · Codex · Gemini)",
                                            "Compétences / Skills (Claude · Codex · Gemini)",
                                        ))
                                        .font(theme::semibold(16.0))
                                        .color(TEXT),
                                    );
                                    if Self::gold_button(
                                        ui,
                                        &self.tr("+ Create skill", "+ Créer un skill"),
                                    ) {
                                        self.skill_dialog_open = !self.skill_dialog_open;
                                    }
                                    if ui
                                        .button(self.tr(
                                            "📁 Import folder (.skills / Claude / Codex / Gemini)",
                                            "📁 Importer un dossier (.skills / Claude / Codex / Gemini)",
                                        ))
                                        .clicked()
                                    {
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
                                    if ui
                                        .button(self.tr("📂 Open folder", "📂 Ouvrir le dossier"))
                                        .clicked()
                                    {
                                        let dir = store::data_dir().join("skills");
                                        let _ = std::fs::create_dir_all(&dir);
                                        let _ =
                                            std::process::Command::new("explorer").arg(dir).spawn();
                                    }
                                });
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(self.tr(
                                            "Import any skill playbook from a GitHub link (Claude SKILL.md / CLAUDE.md, OpenAI Codex AGENTS.md + scripts/, or Google Gemini SKILL.md / GEMINI.md) or from a local folder.",
                                            "Importez n'importe quel skill depuis un lien GitHub (Claude SKILL.md / CLAUDE.md, OpenAI Codex AGENTS.md + scripts/, ou Google Gemini SKILL.md / GEMINI.md) ou depuis un dossier local.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    )
                                    .wrap(),
                                );

                                ui.add_space(12.0);
                                // GitHub Import Box
                                egui::Frame::NONE
                                    .fill(egui::Color32::from_rgb(0x13, 0x13, 0x13))
                                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                                    .corner_radius(8.0)
                                    .inner_margin(12.0)
                                    .show(ui, |ui| {
                                        ui.set_max_width((card_inner_w - 24.0).max(200.0));
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "🔗 Import from GitHub URL (Claude, Codex, or Gemini skill repository / subfolder / SKILL.md)",
                                                "🔗 Importer depuis un lien GitHub (Dépôt, sous-dossier ou fichier SKILL.md Claude / Codex / Gemini)",
                                            ))
                                            .font(theme::semibold(12.5))
                                            .color(GOLD),
                                        );
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            let input_w = (ui.available_width() - 175.0).max(140.0);
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(&mut self.skill_github_url)
                                                    .desired_width(input_w)
                                                    .hint_text("https://github.com/anthropics/skills/tree/main/skills/..."),
                                            );
                                            let enter_pressed = resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            let btn_label = if self.importing_skill {
                                                self.tr("Importing...", "Importation...")
                                            } else {
                                                self.tr("⬇ Import GitHub", "⬇ Importer GitHub")
                                            };
                                            let btn = ui.add_enabled(
                                                !self.importing_skill
                                                    && !self.skill_github_url.trim().is_empty(),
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
                                                let url = self.skill_github_url.trim().to_string();
                                                let tx = self.tx.clone();
                                                let ctx = self.ctx.clone();
                                                std::thread::spawn(move || {
                                                    let res =
                                                        crate::skills::import_from_github(&url);
                                                    deliver(&tx, &ctx, Msg::SkillImported(res));
                                                });
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Quick GitHub packs:",
                                                    "Packs GitHub en 1 clic :",
                                                ))
                                                .size(11.5)
                                                .color(MUTED),
                                            );
                                            for (pack_label, pack_url) in [
                                                (
                                                    "⚡ + Co-op Anything (cranebeaker/coop-anything · 14 Skills + MCP + Plugin)",
                                                    "https://github.com/cranebeaker/coop-anything",
                                                ),
                                                (
                                                    "+ Anthropic Official Skills",
                                                    "https://github.com/anthropics/skills",
                                                ),
                                            ] {
                                                let pack_btn = ui.add_enabled(
                                                    !self.importing_skill,
                                                    egui::Button::new(
                                                        egui::RichText::new(pack_label)
                                                            .size(11.5)
                                                            .color(GOLD),
                                                    )
                                                    .fill(SURFACE_RAISED)
                                                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                                                    .corner_radius(6.0),
                                                );
                                                if pack_btn.clicked() && !self.importing_skill {
                                                    self.skill_github_url = pack_url.to_string();
                                                    self.importing_skill = true;
                                                    let url = pack_url.to_string();
                                                    let tx = self.tx.clone();
                                                    let ctx = self.ctx.clone();
                                                    std::thread::spawn(move || {
                                                        let res =
                                                            crate::skills::import_from_github(&url);
                                                        deliver(&tx, &ctx, Msg::SkillImported(res));
                                                    });
                                                }
                                            }
                                        });
                                    });

                                if self.skill_dialog_open {
                                    ui.add_space(12.0);
                                    egui::Frame::NONE
                                        .fill(SURFACE_RAISED)
                                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                                        .corner_radius(8.0)
                                        .inner_margin(12.0)
                                        .show(ui, |ui| {
                                            ui.set_max_width((card_inner_w - 24.0).max(200.0));
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Skill name",
                                                    "Nom de la compétence",
                                                ))
                                                .size(12.0)
                                                .color(MUTED),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.new_skill_name)
                                                    .desired_width(f32::INFINITY)
                                                    .hint_text("ex: rust-security-audit"),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Short description",
                                                    "Description courte",
                                                ))
                                                .size(12.0)
                                                .color(MUTED),
                                            );
                                            let desc_hint = self.tr(
                                                "When should the agent use this skill?",
                                                "Quand l'agent doit-il utiliser cette compétence ?",
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.new_skill_desc)
                                                    .desired_width(f32::INFINITY)
                                                    .hint_text(desc_hint),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(self.tr(
                                                    "Instructions (Markdown)",
                                                    "Instructions (Markdown)",
                                                ))
                                                .size(12.0)
                                                .color(MUTED),
                                            );
                                            ui.add(
                                                egui::TextEdit::multiline(&mut self.new_skill_body)
                                                    .desired_rows(5)
                                                    .desired_width(f32::INFINITY)
                                                    .hint_text("# Steps\n1. Inspect...\n2. Verify..."),
                                            );
                                            ui.add_space(8.0);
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
                                }

                                ui.add_space(14.0);
                                let all_skills = crate::skills::load_dynamic(
                                    active_ws_for_skills.as_deref(),
                                    &self.extra_folders,
                                    &[],
                                    &self.prefs.disabled_plugins,
                                );
                                for skill in all_skills {
                                    let mut enabled =
                                        !self.prefs.disabled_skills.contains(&skill.name);
                                    egui::Frame::NONE
                                        .fill(egui::Color32::from_rgb(0x14, 0x14, 0x14))
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            egui::Color32::from_rgb(0x26, 0x26, 0x26),
                                        ))
                                        .corner_radius(8.0)
                                        .inner_margin(12.0)
                                        .show(ui, |ui| {
                                            let row_max_w = (card_inner_w - 26.0).max(200.0);
                                            ui.set_max_width(row_max_w);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                if Self::toggle_switch(ui, &mut enabled) {
                                                    skill_toggles
                                                        .push((skill.name.clone(), enabled));
                                                }
                                                ui.label(
                                                    egui::RichText::new(&skill.name)
                                                        .font(theme::semibold(13.5))
                                                        .color(TEXT),
                                                );
                                                let (badge_txt, badge_col) = if skill.builtin {
                                                    (self.tr("BUILT-IN", "INTÉGRÉ"), GOLD)
                                                } else if skill.source == "codex" {
                                                    ("CODEX".to_string(), GREEN)
                                                } else if skill.source == "claude" {
                                                    (
                                                        "CLAUDE".to_string(),
                                                        egui::Color32::from_rgb(0xE2, 0x9B, 0x82),
                                                    )
                                                } else if skill.source == "gemini" {
                                                    ("GEMINI".to_string(), BLUE)
                                                } else if skill.source.starts_with("plugin:") {
                                                    (skill.source.to_uppercase(), GOLD)
                                                } else if skill.source == "workspace" {
                                                    (self.tr("WORKSPACE", "PROJET"), BLUE)
                                                } else {
                                                    (
                                                        self.tr(
                                                            "CLAUDE / CODEX / GEMINI",
                                                            "PERSONNALISÉ",
                                                        ),
                                                        GREEN,
                                                    )
                                                };
                                                egui::Frame::NONE
                                                    .fill(SURFACE_RAISED)
                                                    .stroke(egui::Stroke::new(1.0, BORDER))
                                                    .corner_radius(4.0)
                                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(badge_txt)
                                                                .size(10.0)
                                                                .color(badge_col),
                                                        );
                                                    });

                                                if !skill.builtin {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 6.0;
                                                            if ui
                                                                .small_button(
                                                                    egui::RichText::new(self.tr(
                                                                        "Delete",
                                                                        "Supprimer",
                                                                    ))
                                                                    .color(RED),
                                                                )
                                                                .clicked()
                                                            {
                                                                delete_skill =
                                                                    Some(skill.name.clone());
                                                            }
                                                            if let Some(ref folder) = skill.folder {
                                                                if ui
                                                                    .small_button(self.tr(
                                                                        "📁 Folder",
                                                                        "📁 Dossier",
                                                                    ))
                                                                    .on_hover_text(
                                                                        folder
                                                                            .display()
                                                                            .to_string(),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    let _ = std::process::Command::new("explorer")
                                                                        .arg(folder)
                                                                        .spawn();
                                                                }
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                            ui.add_space(6.0);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&skill.description)
                                                        .size(12.5)
                                                        .color(TEXT_SOFT),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    ui.add_space(8.0);
                                }
                            });

                        ui.add_space(18.0);

                        // ── SECTION 2: Outils intégrés de l'agent ──
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(12.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_max_width(card_inner_w);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Built-in Agent Tools",
                                        "Outils intégrés de l'agent",
                                    ))
                                    .font(theme::semibold(16.0))
                                    .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(self.tr(
                                            "Enable or disable native tools available to the agent during conversations.",
                                            "Activez ou désactivez les outils natifs mis à disposition de l'agent.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(12.0);
                                for tool in crate::tools::definitions() {
                                    let name = tool["function"]["name"]
                                        .as_str()
                                        .unwrap_or("")
                                        .to_string();
                                    let description =
                                        tool["function"]["description"].as_str().unwrap_or("");
                                    let locked = name == "finish";
                                    let mut enabled =
                                        locked || !self.prefs.disabled_tools.contains(&name);
                                    egui::Frame::NONE
                                        .fill(egui::Color32::from_rgb(0x14, 0x14, 0x14))
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            egui::Color32::from_rgb(0x26, 0x26, 0x26),
                                        ))
                                        .corner_radius(8.0)
                                        .inner_margin(10.0)
                                        .show(ui, |ui| {
                                            ui.set_max_width((card_inner_w - 22.0).max(200.0));
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                if locked {
                                                    let mut on = true;
                                                    let _ = Self::toggle_switch(ui, &mut on);
                                                } else if Self::toggle_switch(ui, &mut enabled) {
                                                    tool_toggles.push((name.clone(), enabled));
                                                }
                                                ui.label(
                                                    egui::RichText::new(&name)
                                                        .font(theme::semibold(13.0))
                                                        .color(GOLD),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(description)
                                                            .size(12.0)
                                                            .color(TEXT_SOFT),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                        });
                                    ui.add_space(6.0);
                                }
                            });

                        ui.add_space(18.0);

                        // ── SECTION 3: Serveurs MCP (Model Context Protocol) ──
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(12.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_max_width(card_inner_w);
                                let mut mcp_config =
                                    crate::mcp::McpConfig::load_with_plugins(&self.prefs.disabled_plugins);
                                let mut mcp_changed = false;

                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "MCP Tool Servers (Model Context Protocol)",
                                            "Serveurs d'outils MCP (Model Context Protocol)",
                                        ))
                                        .font(theme::semibold(16.0))
                                        .color(TEXT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(self.tr(
                                                    "📂 Open mcp.json",
                                                    "📂 Ouvrir mcp.json",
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
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(self.tr(
                                            "MCP servers (Stdio, SSE & Streamable HTTP, plus plugin-bundled `.mcp.json` servers like `coop-anything`) hot-reload into DeepSeek and all active models without restarting.",
                                            "Les serveurs MCP (Stdio, SSE & Streamable HTTP, ainsi que les serveurs `.mcp.json` des plugins comme `coop-anything`) se rechargent à chaud dans DeepSeek et votre IA sans relancer l'application.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(12.0);

                                if mcp_config.servers.is_empty() {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "No MCP server configured yet. Add one below or import a plugin/skill repository containing `.mcp.json`.",
                                            "Aucun serveur MCP configuré. Ajoutez-en un ci-dessous ou importez un dépôt contenant `.mcp.json`.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                } else {
                                    let srv_names: Vec<String> =
                                        mcp_config.servers.keys().cloned().collect();
                                    let mut to_remove: Option<String> = None;
                                    for srv_name in srv_names {
                                        if let Some(srv) = mcp_config.servers.get_mut(&srv_name) {
                                            egui::Frame::NONE
                                                .fill(egui::Color32::from_rgb(0x14, 0x14, 0x14))
                                                .stroke(egui::Stroke::new(
                                                    1.0,
                                                    egui::Color32::from_rgb(0x26, 0x26, 0x26),
                                                ))
                                                .corner_radius(8.0)
                                                .inner_margin(10.0)
                                                .show(ui, |ui| {
                                                    ui.set_max_width(
                                                        (card_inner_w - 22.0).max(200.0),
                                                    );
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 10.0;
                                                        if Self::toggle_switch(
                                                            ui,
                                                            &mut srv.enabled,
                                                        ) {
                                                            mcp_changed = true;
                                                        }
                                                        ui.label(
                                                            egui::RichText::new(&srv_name)
                                                                .font(theme::semibold(13.0))
                                                                .color(GOLD),
                                                        );
                                                        ui.label(
                                                            egui::RichText::new(
                                                                srv.display_target(),
                                                            )
                                                            .size(11.5)
                                                            .monospace()
                                                            .color(
                                                                if srv.effective_url().is_some() {
                                                                    GREEN
                                                                } else {
                                                                    TEXT_SOFT
                                                                },
                                                            ),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if ui
                                                                    .small_button(
                                                                        egui::RichText::new(
                                                                            self.tr(
                                                                                "Delete",
                                                                                "Supprimer",
                                                                            ),
                                                                        )
                                                                        .color(RED),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    to_remove =
                                                                        Some(srv_name.clone());
                                                                }
                                                            },
                                                        );
                                                    });
                                                });
                                            ui.add_space(6.0);
                                        }
                                    }
                                    if let Some(rem) = to_remove {
                                        mcp_config.servers.remove(&rem);
                                        mcp_changed = true;
                                    }
                                }

                                ui.add_space(10.0);
                                let mcp_name_hint =
                                    self.tr("Name (e.g. coop-anything)", "Nom (ex: coop-anything)");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_name)
                                            .desired_width(130.0)
                                            .hint_text(mcp_name_hint),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_command)
                                            .desired_width(170.0)
                                            .hint_text("python / npx / uvx / https://..."),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_args)
                                            .desired_width(240.0)
                                            .hint_text("args ou JSON {\"mcpServers\": ...}"),
                                    );
                                    if Self::gold_button(ui, &self.tr("+ Add MCP", "+ Ajouter MCP"))
                                    {
                                        let name = self.new_mcp_name.trim().to_string();
                                        let cmd = self.new_mcp_command.trim().to_string();
                                        let raw_args = self.new_mcp_args.trim().to_string();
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
                                            match mcp_config.import_json_or_url(&name, snippet) {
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
                                                    headers: std::collections::BTreeMap::new(),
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

                                if mcp_changed {
                                    if let Err(err) = mcp_config.save() {
                                        self.toast(err, true);
                                    } else {
                                        self.toast(
                                            self.tr(
                                                "MCP config saved (live reloaded).",
                                                "Configuration MCP enregistrée (rechargée à chaud).",
                                            ),
                                            false,
                                        );
                                    }
                                }
                            });

                        ui.add_space(18.0);
                        for (folder, label) in [
                            ("plugins", self.tr("Plugins", "Plugins")),
                            (
                                "extensions",
                                self.tr("Apps & Extensions", "Applications & Extensions"),
                            ),
                        ] {
                            egui::Frame::NONE
                                .fill(SURFACE)
                                .stroke(egui::Stroke::new(1.0, BORDER))
                                .corner_radius(12.0)
                                .inner_margin(18.0)
                                .show(ui, |ui| {
                                    ui.set_max_width(card_inner_w);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(label)
                                                .font(theme::semibold(15.0))
                                                .color(TEXT),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .button(self.tr(
                                                        "Open folder",
                                                        "Ouvrir le dossier",
                                                    ))
                                                    .clicked()
                                                {
                                                    let dir = store::data_dir().join(folder);
                                                    let _ = std::fs::create_dir_all(&dir);
                                                    let _ = std::process::Command::new("explorer")
                                                        .arg(dir)
                                                        .spawn();
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(8.0);
                                    if folder == "plugins" {
                                        let mut gh_enabled = self.github.enabled;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 10.0;
                                            if Self::toggle_switch(ui, &mut gh_enabled) {
                                                github_plugin_toggle = Some(gh_enabled);
                                            }
                                            ui.label(
                                                egui::RichText::new("github (Built-in Plugin)")
                                                    .font(theme::semibold(13.0))
                                                    .color(GOLD),
                                            );
                                            if ui
                                                .small_button(self.tr("Configure", "Configurer"))
                                                .clicked()
                                            {
                                                self.open_settings();
                                                self.settings_section = 9;
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                    let items = store::installed_folder(folder);
                                    if items.is_empty() {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}  {}",
                                                self.tr(
                                                    "Drop packages (with SKILL.md or mcp.json) into:",
                                                    "Placez vos paquets (avec SKILL.md ou mcp.json) dans :"
                                                ),
                                                store::data_dir().join(folder).display()
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    } else {
                                        for item in items {
                                            let item_dir = store::data_dir().join(folder).join(&item);
                                            let has_mcp = item_dir.join(".mcp.json").is_file()
                                                || item_dir.join("mcp.json").is_file()
                                                || item_dir.join("plugin.json").is_file();
                                            let has_playbook = item_dir.join("AGENTS.md").is_file()
                                                || item_dir.join("CLAUDE.md").is_file()
                                                || item_dir.join("SKILL.md").is_file();
                                            let has_subskills = item_dir.join(".agents/skills").is_dir()
                                                || item_dir.join(".claude/skills").is_dir()
                                                || item_dir.join("skills").is_dir();
                                            let mut enabled = !self
                                                .prefs
                                                .disabled_plugins
                                                .iter()
                                                .any(|p| p.eq_ignore_ascii_case(&item));
                                            egui::Frame::NONE
                                                .fill(egui::Color32::from_rgb(0x14, 0x14, 0x14))
                                                .stroke(egui::Stroke::new(
                                                    1.0,
                                                    egui::Color32::from_rgb(0x26, 0x26, 0x26),
                                                ))
                                                .corner_radius(8.0)
                                                .inner_margin(10.0)
                                                .show(ui, |ui| {
                                                    ui.set_max_width(
                                                        (card_inner_w - 22.0).max(200.0),
                                                    );
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 8.0;
                                                        if Self::toggle_switch(ui, &mut enabled) {
                                                            plugin_toggles
                                                                .push((item.clone(), enabled));
                                                        }
                                                        ui.label(
                                                            egui::RichText::new(&item)
                                                                .font(theme::semibold(13.0))
                                                                .color(TEXT),
                                                        );
                                                        if has_mcp {
                                                            egui::Frame::NONE
                                                                .fill(SURFACE_RAISED)
                                                                .stroke(egui::Stroke::new(1.0, BORDER))
                                                                .corner_radius(4.0)
                                                                .inner_margin(egui::Margin::symmetric(6, 2))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new("MCP SERVER")
                                                                            .size(10.0)
                                                                            .color(GOLD),
                                                                    );
                                                                });
                                                        }
                                                        if has_playbook {
                                                            egui::Frame::NONE
                                                                .fill(SURFACE_RAISED)
                                                                .stroke(egui::Stroke::new(1.0, BORDER))
                                                                .corner_radius(4.0)
                                                                .inner_margin(egui::Margin::symmetric(6, 2))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new("PLAYBOOK")
                                                                            .size(10.0)
                                                                            .color(GREEN),
                                                                    );
                                                                });
                                                        }
                                                        if has_subskills {
                                                            egui::Frame::NONE
                                                                .fill(SURFACE_RAISED)
                                                                .stroke(egui::Stroke::new(1.0, BORDER))
                                                                .corner_radius(4.0)
                                                                .inner_margin(egui::Margin::symmetric(6, 2))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        egui::RichText::new("SUB-SKILLS")
                                                                            .size(10.0)
                                                                            .color(BLUE),
                                                                    );
                                                                });
                                                        }
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if ui
                                                                    .small_button(self.tr(
                                                                        "📁 Folder",
                                                                        "📁 Dossier",
                                                                    ))
                                                                    .clicked()
                                                                {
                                                                    let _ = std::process::Command::new("explorer")
                                                                        .arg(&item_dir)
                                                                        .spawn();
                                                                }
                                                            },
                                                        );
                                                    });
                                                });
                                            ui.add_space(6.0);
                                        }
                                    }
                                });
                            ui.add_space(14.0);
                        }
                        ui.add_space(24.0);
                    });
                });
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
        let body = self.page_header(ui, "Automate");
        let mut body_ui = self.page_body(ui, body);
        let width = (body_ui.available_width() - 80.0).min(760.0).max(280.0);
        let padding = ((body_ui.available_width() - width) / 2.0).max(0.0);
        let mut run: Option<String> = None;
        let mut remove: Option<String> = None;
        let mut toggle: Option<(String, bool)> = None;
        let mut create = false;
        egui::ScrollArea::vertical().id_salt("automations-scroll").show(&mut body_ui, |ui| {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(padding);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(self.tr("Automations", "Automatisations")).font(theme::semibold(14.0)).color(TEXT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(self.tr("New automation", "Nouvelle automatisation")).clicked() {
                                create = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    if self.automations.is_empty() {
                        ui.label(
                            egui::RichText::new(self.tr(
                                "No automations yet. Create one to run a saved prompt as a conversation.",
                                "Aucune automatisation. Creez-en une pour lancer un prompt enregistre.",
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    }
                    for automation in self.automations.clone() {
                        ui.add_space(8.0);
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .corner_radius(8.0)
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&automation.name).size(13.5).color(TEXT));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.button(self.tr("Delete", "Supprimer")).clicked() {
                                            remove = Some(automation.id.clone());
                                        }
                                        if ui.button(self.tr("Run", "Lancer")).clicked() {
                                            run = Some(automation.prompt.clone());
                                        }
                                        let mut enabled = automation.enabled;
                                        if ui.checkbox(&mut enabled, self.tr("Enabled", "Active")).changed() {
                                            toggle = Some((automation.id.clone(), enabled));
                                        }
                                    });
                                });
                                if !automation.prompt.trim().is_empty() {
                                    ui.label(egui::RichText::new(&automation.prompt).size(12.0).color(MUTED));
                                }
                            });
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
        if let Some(id) = remove {
            let _ = store::delete_automation(&id);
            self.refresh_automations();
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
        egui::Window::new(self.tr("New automation", "Nouvelle automatisation"))
            .collapsible(false)
            .resizable(false)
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
                let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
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
        let body = self.page_header(ui, &self.t("SIDEBAR$SETTINGS"));
        let mut body_ui = self.page_body(ui, body);
        let nav_w = 240.0;
        let sections = [
            (
                self.tr("Agent", "Agent"),
                self.tr("Profiles & behavior", "Profils & comportement"),
            ),
            (
                self.tr("LLM", "LLM"),
                self.tr("Providers, models & keys", "Fournisseurs, modèles & clés"),
            ),
            (
                self.tr("Model router", "Routeur de modèles"),
                self.tr("Auto-route fast vs deep", "Routage rapide vs complexe"),
            ),
            (
                self.tr("Condenser", "Condenseur"),
                self.tr("Context compaction", "Compression du contexte"),
            ),
            (
                self.tr("Agent context", "Contexte de l'agent"),
                self.tr("System prompt & rules", "Prompt système & règles"),
            ),
            (
                self.tr("Verification", "Vérification"),
                self.tr("Safety & guardrails", "Sécurité & garde-fous"),
            ),
            (
                self.tr("Application", "Application"),
                self.tr("Language, Git & UI", "Langue, Git & interface"),
            ),
            (
                self.tr("Secrets", "Secrets"),
                self.tr("Encrypted keys & env", "Clés chiffrées & variables"),
            ),
            (
                self.tr("MCP", "MCP"),
                self.tr("Tool servers", "Serveurs d'outils"),
            ),
            (
                self.tr("GitHub", "GitHub"),
                self.tr(
                    "Repository access & code updates",
                    "Accès dépôt & mise à jour du code",
                ),
            ),
        ];
        let nav_rect = egui::Rect::from_min_size(
            body_ui.max_rect().left_top(),
            egui::vec2(nav_w, body_ui.max_rect().height()),
        );
        body_ui.painter().vline(
            nav_rect.right(),
            nav_rect.y_range(),
            egui::Stroke::new(1.0, BORDER),
        );
        let content_rect = egui::Rect::from_min_max(
            egui::pos2(nav_rect.right() + 28.0, body_ui.max_rect().top() + 20.0),
            egui::pos2(body_ui.max_rect().right() - 28.0, body_ui.max_rect().bottom()),
        );
        let mut nav = body_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(nav_rect.shrink2(egui::vec2(12.0, 14.0)))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        for (index, (label, subtitle)) in sections.iter().enumerate() {
            let (rect, response) =
                nav.allocate_exact_size(egui::vec2(nav.available_width(), 44.0), egui::Sense::click());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            let active = index == self.settings_section;
            if active {
                nav.painter().rect_filled(rect, 8.0, SURFACE_RAISED);
                nav.painter().rect_stroke(
                    rect,
                    8.0,
                    egui::Stroke::new(1.0, BORDER_STRONG),
                    egui::StrokeKind::Inside,
                );
                let pill = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 3.0, rect.center().y - 10.0),
                    egui::vec2(3.0, 20.0),
                );
                nav.painter().rect_filled(pill, 1.5, GOLD);
            } else if response.hovered() {
                nav.painter().rect_filled(rect, 8.0, SURFACE);
            }
            nav.painter().text(
                egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
                egui::Align2::LEFT_CENTER,
                label,
                theme::semibold(13.0),
                if active { TEXT } else { TEXT_SOFT },
            );
            nav.painter().text(
                egui::pos2(rect.left() + 14.0, rect.top() + 30.0),
                egui::Align2::LEFT_CENTER,
                subtitle,
                egui::FontId::proportional(11.0),
                MUTED,
            );
            if response.clicked() {
                self.settings_section = index;
            }
            nav.add_space(2.0);
        }
        nav.add_space(12.0);
        let card = egui::Rect::from_min_size(
            egui::pos2(nav.max_rect().left(), nav.cursor().top()),
            egui::vec2(nav.available_width(), 58.0),
        );
        nav.painter().rect_filled(card, 8.0, SURFACE);
        nav.painter().rect_stroke(
            card,
            8.0,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        nav.painter().text(
            egui::pos2(card.left() + 12.0, card.top() + 18.0),
            egui::Align2::LEFT_CENTER,
            "MashFlow",
            theme::semibold(12.5),
            TEXT_SOFT,
        );
        nav.painter().text(
            egui::pos2(card.left() + 12.0, card.top() + 36.0),
            egui::Align2::LEFT_CENTER,
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            egui::FontId::proportional(11.0),
            MUTED,
        );
        nav.painter().text(
            egui::pos2(card.right() - 12.0, card.center().y),
            egui::Align2::RIGHT_CENTER,
            self.tr("About", "À propos"),
            egui::FontId::proportional(11.0),
            GOLD,
        );
        let card_resp = nav.interact(card, egui::Id::new("settings-about"), egui::Sense::click());
        if card_resp.clicked() {
            self.about_open = true;
        }
        nav.add_space(64.0);
        nav.label(
            egui::RichText::new(format!(
                "{} {}",
                self.tr("Stored in", "Stocké dans"),
                store::data_dir().display()
            ))
            .size(10.5)
            .color(MUTED),
        );

        let mut content = body_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("settings-content")
            .auto_shrink([false, false])
            .show(&mut content, |ui| {
                let max_w = ui.available_width().min(720.0);
                ui.set_max_width(max_w);
                match self.settings_section {
                    0 => {
                        ui.label(
                            egui::RichText::new(self.tr("Agent Configuration", "Configuration de l'agent"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Manage reusable agent profiles, execution limits, and run-time behavior.",
                                "Gérez les profils d'agent réutilisables, les limites d'exécution et le comportement en cours d'exécution.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(16.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 34.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Active LLM Profile", "Profil LLM actif"))
                                        .font(theme::semibold(14.0))
                                        .color(TEXT),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let has_key = self.llm.api_key().is_some();
                                    let dot_color = if has_key { GREEN } else { GOLD };
                                    let (dot_r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                                    ui.painter().circle_filled(dot_r.center(), 4.0, dot_color);
                                    ui.label(
                                        egui::RichText::new(self.llm.info().label)
                                            .font(theme::semibold(13.5))
                                            .color(TEXT),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("• {}", self.llm.model()))
                                            .size(13.0)
                                            .monospace()
                                            .color(TEXT_SOFT),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .button(self.tr("Configure LLM →", "Configurer le LLM →"))
                                            .clicked()
                                        {
                                            self.settings_section = 1;
                                        }
                                    });
                                });

                                if !self.prefs.agent_profiles.is_empty() {
                                    ui.add_space(12.0);
                                    ui.separator();
                                    ui.add_space(8.0);
                                    ui.label(
                                        egui::RichText::new(self.tr("Saved Profiles", "Profils enregistrés"))
                                            .size(12.0)
                                            .color(MUTED),
                                    );
                                    ui.add_space(6.0);
                                    let mut apply_idx: Option<usize> = None;
                                    let mut delete_idx: Option<usize> = None;
                                    for (idx, profile) in self.prefs.agent_profiles.iter().enumerate() {
                                        let is_active = self.llm.active == profile.provider
                                            && self.llm.model() == profile.model;
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(&profile.name)
                                                    .font(theme::semibold(13.0))
                                                    .color(if is_active { GOLD } else { TEXT }),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "({} / {})",
                                                    providers::provider(&profile.provider).label,
                                                    profile.model
                                                ))
                                                .size(12.0)
                                                .color(MUTED),
                                            );
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button(self.tr("Delete", "Supprimer")).clicked() {
                                                    delete_idx = Some(idx);
                                                }
                                                if !is_active
                                                    && ui.small_button(self.tr("Activate", "Activer")).clicked()
                                                {
                                                    apply_idx = Some(idx);
                                                }
                                            });
                                        });
                                        ui.add_space(4.0);
                                    }
                                    if let Some(idx) = apply_idx {
                                        if let Some(p) = self.prefs.agent_profiles.get(idx).cloned() {
                                            self.llm.active = p.provider.clone();
                                            self.llm.entry_mut(&p.provider).model = p.model.clone();
                                            self.llm.save();
                                            self.settings_draft = self.llm.clone();
                                            self.settings_provider = p.provider;
                                            self.settings_model = p.model;
                                            self.prefs.max_iterations = p.max_iterations;
                                            if !p.system_prompt.is_empty() {
                                                self.prefs.custom_system_prompt = p.system_prompt;
                                            }
                                            self.prefs.disabled_tools = p.disabled_tools;
                                            self.save_prefs();
                                            self.sync_active_model_to_conversation();
                                            self.toast(
                                                self.tr("Profile activated.", "Profil activé."),
                                                false,
                                            );
                                        }
                                    }
                                    if let Some(idx) = delete_idx {
                                        self.prefs.agent_profiles.remove(idx);
                                        self.save_prefs();
                                    }
                                }

                                ui.add_space(10.0);
                                let profile_hint = self.tr("New profile name...", "Nom du nouveau profil...");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_profile_name)
                                            .desired_width(220.0)
                                            .hint_text(profile_hint),
                                    );
                                    if ui
                                        .button(self.tr("Save current as profile", "Enregistrer comme profil"))
                                        .clicked()
                                    {
                                        let name = if self.new_profile_name.trim().is_empty() {
                                            format!("{} - {}", self.llm.info().label, self.llm.model())
                                        } else {
                                            self.new_profile_name.trim().to_string()
                                        };
                                        self.prefs.agent_profiles.push(crate::model::AgentProfile {
                                            id: format!("profile-{}", self.prefs.agent_profiles.len() + 1),
                                            name,
                                            provider: self.llm.active.clone(),
                                            model: self.llm.model(),
                                            system_prompt: self.prefs.custom_system_prompt.clone(),
                                            max_iterations: self.prefs.max_iterations,
                                            disabled_tools: self.prefs.disabled_tools.clone(),
                                        });
                                        self.new_profile_name.clear();
                                        self.save_prefs();
                                        self.toast(self.tr("Profile saved.", "Profil enregistré."), false);
                                    }
                                });
                            });

                        ui.add_space(16.0);
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(16.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 34.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Execution & Behavior", "Exécution & Comportement"))
                                        .font(theme::semibold(14.0))
                                        .color(TEXT),
                                );
                                ui.add_space(12.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Max tool iterations per turn:",
                                            "Nombre max d'itérations d'outils par tour :",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                    let mut max_iter = self.prefs.max_iterations.min(1_000_000);
                                    let inf_label = self.tr("∞ Infinite", "∞ Illimité");
                                    let slider = egui::Slider::new(&mut max_iter, 0..=1_000_000)
                                        .logarithmic(true)
                                        .custom_formatter(move |n, _| {
                                            if n < 1.0 {
                                                inf_label.clone()
                                            } else {
                                                format!("{} steps", n as usize)
                                            }
                                        });
                                    if ui.add(slider).changed() {
                                        self.prefs.max_iterations = max_iter;
                                        self.save_prefs();
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let presets: [(usize, String); 6] = [
                                        (0, self.tr("∞ Infinite", "∞ Illimité")),
                                        (100, "100".to_string()),
                                        (1_000, "1 000".to_string()),
                                        (10_000, "10 000".to_string()),
                                        (100_000, "100 000".to_string()),
                                        (1_000_000, "1 000 000".to_string()),
                                    ];
                                    for (val, label) in presets {
                                        let active = self.prefs.max_iterations == val;
                                        let btn = egui::Button::new(
                                            egui::RichText::new(label)
                                                .size(11.5)
                                                .font(theme::semibold(11.5))
                                                .color(if active { BASE } else { TEXT_SOFT }),
                                        )
                                        .fill(if active { GOLD } else { SURFACE_RAISED })
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            if active { GOLD } else { BORDER_STRONG },
                                        ))
                                        .corner_radius(6.0);
                                        if ui.add(btn).clicked() {
                                            self.prefs.max_iterations = val;
                                            self.save_prefs();
                                        }
                                    }
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    let mut auto_title = self.prefs.auto_title;
                                    if Self::toggle_switch(ui, &mut auto_title) {
                                        self.prefs.auto_title = auto_title;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Automatically title new conversations from the first message",
                                            "Renommer automatiquement les nouvelles conversations dès le premier message",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });
                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Message during a run", "Message pendant une exécution"))
                                        .font(theme::semibold(13.0))
                                        .color(TEXT),
                                );
                                ui.add_space(4.0);
                                let mut wait = self.send_mode() != "direct";
                                if ui
                                    .radio_value(
                                        &mut wait,
                                        true,
                                        self.tr(
                                            "Wait for the current run (queued)",
                                            "Attendre la fin de l'exécution (mise en file)",
                                        ),
                                    )
                                    .changed()
                                {
                                    self.prefs.send_mode = if wait { "queue".into() } else { "direct".into() };
                                    self.save_prefs();
                                }
                                if ui
                                    .radio_value(
                                        &mut wait,
                                        false,
                                        self.tr(
                                            "Stop the agent and send now (direct)",
                                            "Arrêter l'agent et envoyer immédiatement (direct)",
                                        ),
                                    )
                                    .changed()
                                {
                                    self.prefs.send_mode = if wait { "queue".into() } else { "direct".into() };
                                    self.save_prefs();
                                }
                                ui.add_space(16.0);
                                ui.separator();
                                ui.add_space(12.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Crash & App-Close Auto-Recovery",
                                        "Reprise Automatique après Fermeture ou Crash",
                                    ))
                                    .font(theme::semibold(13.5))
                                    .color(TEXT),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let mut auto_resume = self.prefs.auto_resume_interrupted;
                                    if Self::toggle_switch(ui, &mut auto_resume) {
                                        self.prefs.auto_resume_interrupted = auto_resume;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Automatically resume interrupted tasks on startup when the app closes or crashes",
                                            "Reprendre automatiquement les tâches en cours au démarrage après une fermeture ou un crash",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Auto-Continue Recovery Prompt (sent to the AI on restart):",
                                            "Prompt de reprise autonome (envoyé à l'IA au redémarrage) :",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                    if !self.prefs.crash_recovery_prompt.trim().is_empty()
                                        && ui
                                            .small_button(self.tr("Reset to default", "Réinitialiser par défaut"))
                                            .clicked()
                                    {
                                        self.prefs.crash_recovery_prompt.clear();
                                        self.save_prefs();
                                    }
                                });
                                ui.add_space(4.0);
                                let mut prompt_buf = if self.prefs.crash_recovery_prompt.trim().is_empty() {
                                    engine::CRASH_RECOVERY_PROMPT.to_string()
                                } else {
                                    self.prefs.crash_recovery_prompt.clone()
                                };
                                if ui
                                    .add(
                                        egui::TextEdit::multiline(&mut prompt_buf)
                                            .desired_rows(5)
                                            .desired_width(f32::INFINITY)
                                            .font(egui::TextStyle::Monospace),
                                    )
                                    .changed()
                                {
                                    if prompt_buf.trim() == engine::CRASH_RECOVERY_PROMPT.trim() {
                                        self.prefs.crash_recovery_prompt.clear();
                                    } else {
                                        self.prefs.crash_recovery_prompt = prompt_buf;
                                    }
                                    self.save_prefs();
                                }
                            });
                    }
                    1 => {
                        ui.label(
                            egui::RichText::new(self.tr("LLM Provider & Model", "Fournisseur LLM & Modèle"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Configure your AI provider, API key (encrypted at rest), custom endpoint, and model.",
                                "Configurez votre fournisseur IA, clé API (chiffrée localement), URL personnalisée et modèle.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Select Provider", "Choisir un fournisseur"))
                                        .font(theme::semibold(13.0))
                                        .color(TEXT_SOFT),
                                );
                                ui.add_space(8.0);

                                let mut picked: Option<&'static str> = None;
                                ui.horizontal_wrapped(|ui| {
                                    for info in providers::PROVIDERS {
                                        let is_selected = self.settings_provider == info.id;
                                        let has_key = self
                                            .settings_draft
                                            .providers
                                            .get(info.id)
                                            .map(|e| !e.api_key.trim().is_empty())
                                            .unwrap_or(false)
                                            || info.id == "ollama";
                                        let label = if has_key {
                                            format!("● {}", info.label)
                                        } else {
                                            info.label.to_string()
                                        };
                                        let btn = egui::Button::new(
                                            egui::RichText::new(label).size(12.5).color(if is_selected {
                                                egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                            } else {
                                                TEXT_SOFT
                                            }),
                                        )
                                        .fill(if is_selected { GOLD } else { SURFACE_RAISED })
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            if is_selected { GOLD } else { BORDER_STRONG },
                                        ))
                                        .corner_radius(6.0);
                                        if ui.add(btn).clicked() {
                                            picked = Some(info.id);
                                        }
                                    }
                                });

                                if let Some(id) = picked {
                                    let current = self.settings_provider.clone();
                                    let entry = self.settings_draft.entry_mut(&current);
                                    entry.api_key = self.settings_api_key.trim().to_string();
                                    entry.model = self.settings_model.trim().to_string();
                                    entry.base_url = self.settings_base_url.trim().to_string();
                                    self.settings_provider = id.to_string();
                                    let next = self.settings_draft.entry_mut(id).clone();
                                    self.settings_api_key = next.api_key;
                                    self.settings_model = if next.model.is_empty() {
                                        providers::provider(id).default_model.to_string()
                                    } else {
                                        next.model
                                    };
                                    self.settings_base_url = next.base_url;
                                    self.connection_status = None;
                                }

                                let info = providers::provider(&self.settings_provider);
                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new(if info.id == "ollama" {
                                        self.tr("API Key (optional for local Ollama)", "Clé API (optionnelle pour Ollama local)")
                                    } else {
                                        self.tr("API Key (encrypted at rest)", "Clé API (chiffrée sur le disque)")
                                    })
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.settings_api_key)
                                            .password(!self.settings_show_key)
                                            .desired_width(420.0)
                                            .hint_text(if info.id == "ollama" {
                                                "ollama (optional)"
                                            } else {
                                                "sk-..."
                                            }),
                                    );
                                    if ui
                                        .button(if self.settings_show_key {
                                            self.tr("Hide", "Masquer")
                                        } else {
                                            self.tr("Show", "Afficher")
                                        })
                                        .clicked()
                                    {
                                        self.settings_show_key = !self.settings_show_key;
                                    }
                                });

                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Model ID", "Identifiant du modèle"))
                                        .size(12.5)
                                        .color(MUTED),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.settings_model)
                                        .desired_width(420.0)
                                        .hint_text(info.default_model),
                                );
                                let popular = providers::popular_models(info.id);
                                if !popular.is_empty() {
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.tr("Suggestions:", "Suggestions :"))
                                                .size(11.5)
                                                .color(DIM),
                                        );
                                        for &m in popular {
                                            let active = self.settings_model.trim() == m;
                                            let chip = egui::Button::new(
                                                egui::RichText::new(m)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(if active { GOLD } else { TEXT_SOFT }),
                                            )
                                            .fill(SURFACE_RAISED)
                                            .stroke(egui::Stroke::new(
                                                1.0,
                                                if active { GOLD } else { BORDER },
                                            ))
                                            .corner_radius(5.0);
                                            if ui.add(chip).clicked() {
                                                self.settings_model = m.to_string();
                                            }
                                        }
                                    });
                                }

                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Custom Base URL (leave empty for default endpoint)",
                                        "URL de base personnalisée (laisser vide par défaut)",
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.settings_base_url)
                                        .desired_width(420.0)
                                        .hint_text(info.base_url),
                                );

                                ui.add_space(18.0);
                                ui.horizontal(|ui| {
                                    if Self::gold_button(ui, &self.tr("Save & Activate", "Enregistrer & Activer")) {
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
                                        // `context_limit()` reads the conversation's model: without
                                        // this the ring and the Session panel kept the previous
                                        // model's window (1M model still shown as 128k).
                                        self.sync_active_model_to_conversation();
                                        self.toast(
                                            self.tr("LLM settings saved.", "Paramètres LLM enregistrés."),
                                            false,
                                        );
                                    }
                                    ui.add_space(8.0);
                                    let test_btn = ui.add_enabled(
                                        !self.testing_connection,
                                        egui::Button::new(if self.testing_connection {
                                            self.tr("Testing...", "Test en cours...")
                                        } else {
                                            self.tr("Test connection", "Tester la connexion")
                                        }),
                                    );
                                    if test_btn.clicked() {
                                        self.testing_connection = true;
                                        self.connection_status = None;
                                        let base_url = if self.settings_base_url.trim().is_empty() {
                                            info.base_url.to_string()
                                        } else {
                                            self.settings_base_url.trim().to_string()
                                        };
                                        let api_key = self.settings_api_key.trim().to_string();
                                        let model = if self.settings_model.trim().is_empty() {
                                            info.default_model.to_string()
                                        } else {
                                            self.settings_model.trim().to_string()
                                        };
                                        let tx = self.tx.clone();
                                        std::thread::spawn(move || {
                                            let res = crate::llm::test_connection(&base_url, &api_key, &model);
                                            let _ = tx.send(Msg::ConnectionTest(res));
                                        });
                                    }
                                });

                                if let Some((ok, msg)) = &self.connection_status {
                                    ui.add_space(10.0);
                                    ui.label(
                                        egui::RichText::new(msg)
                                            .size(12.5)
                                            .color(if *ok { GREEN } else { RED }),
                                    );
                                }
                            });
                    }
                    2 => {
                        ui.label(
                            egui::RichText::new(self.tr("Adaptive Model & Skill Router", "Routeur Cognitif de Modèles & Skills"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Choose your routing strategy (Fast, Balance, Perf, Price, or AI Auto) and configure the model for each tier.",
                                "Choisissez votre stratégie de routage (Fast, Balance, Perf, Price ou AI Auto) et configurez le modèle adapté à chaque besoin.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.horizontal(|ui| {
                                    let mut enabled = self.prefs.router_enabled;
                                    if Self::toggle_switch(ui, &mut enabled) {
                                        self.prefs.router_enabled = enabled;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Enable adaptive model routing",
                                            "Activer le routage adaptatif de modèles",
                                        ))
                                        .font(theme::semibold(13.5))
                                        .color(TEXT),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let mut auto_skills = self.prefs.router_auto_skills;
                                    if Self::toggle_switch(ui, &mut auto_skills) {
                                        self.prefs.router_auto_skills = auto_skills;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Automatically inject matching Skills (<active_skills>) into the system prompt",
                                            "Activer automatiquement les Skills pertinents (<active_skills>) selon la demande",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });

                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Routing Preference (Strategy)",
                                        "Préférence de routage (Stratégie)",
                                    ))
                                    .font(theme::semibold(13.5))
                                    .color(TEXT),
                                );
                                ui.add_space(8.0);

                                let modes = [
                                    (
                                        "fast",
                                        self.tr("Fast", "Fast (Vitesse)"),
                                        self.tr("Lowest latency, prefers Fast tier", "Latence minimale, privilégie le modèle rapide"),
                                    ),
                                    (
                                        "balance",
                                        self.tr("Balance", "Balance (Équilibre)"),
                                        self.tr("Smart mix of Fast, Balanced & Deep", "Compromis optimal vitesse / qualité / coût"),
                                    ),
                                    (
                                        "perf",
                                        self.tr("Perf", "Perf (Qualité Max)"),
                                        self.tr("Deep reasoning & mandatory verification", "Raisonnement profond & auto-vérification"),
                                    ),
                                    (
                                        "price",
                                        self.tr("Price", "Price (Économie)"),
                                        self.tr("Minimum cost, escalates only on error", "Coût minimal, escalade uniquement sur erreur"),
                                    ),
                                    (
                                        "ai",
                                        self.tr("AI Auto", "AI Auto (Cognitif)"),
                                        self.tr("LLM classifier picks tier & skills in JSON", "L'IA analyse le besoin et choisit palier & skills"),
                                    ),
                                ];

                                ui.horizontal_wrapped(|ui| {
                                    for (code, title, desc) in modes {
                                        let active = self.prefs.router_preference == code
                                            || (self.prefs.router_preference.is_empty() && code == "balance");
                                        let btn_text = format!("{title}\n{desc}");
                                        let btn = egui::Button::new(
                                            egui::RichText::new(btn_text).size(12.0).color(if active {
                                                egui::Color32::from_rgb(0x1A, 0x1A, 0x1A)
                                            } else {
                                                TEXT_SOFT
                                            }),
                                        )
                                        .fill(if active { GOLD } else { SURFACE_RAISED })
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            if active { GOLD } else { BORDER_STRONG },
                                        ))
                                        .corner_radius(8.0);
                                        if ui.add_sized([155.0, 50.0], btn).clicked() {
                                            self.prefs.router_preference = code.to_string();
                                            self.save_prefs();
                                        }
                                    }
                                });

                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Short prompt threshold (for Balance mode):",
                                            "Seuil de prompt court (mode Balance) :",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                    let mut thresh = self.prefs.router_threshold_chars.max(40);
                                    if ui
                                        .add(egui::Slider::new(&mut thresh, 40..=1200).suffix(" chars"))
                                        .changed()
                                    {
                                        self.prefs.router_threshold_chars = thresh;
                                        self.save_prefs();
                                    }
                                });
                            });

                        ui.add_space(16.0);
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Models by Capability Tier",
                                        "Modèles par palier de besoin",
                                    ))
                                    .font(theme::semibold(14.5))
                                    .color(TEXT),
                                );
                                ui.add_space(12.0);

                                // 1. Fast Tier
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "1. Fast & Price Tier (Quick answers, Prompt Enhancer, Condenser)",
                                        "1. Palier Fast & Price (Réponses rapides, Améliorateur de prompt, Condenseur)",
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(GOLD),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("router-fast-provider")
                                        .width(190.0)
                                        .selected_text(providers::provider(&self.prefs.router_fast_provider).label)
                                        .show_ui(ui, |ui| {
                                            for info in providers::PROVIDERS {
                                                if ui
                                                    .selectable_label(
                                                        self.prefs.router_fast_provider == info.id,
                                                        info.label,
                                                    )
                                                    .clicked()
                                                {
                                                    self.prefs.router_fast_provider = info.id.to_string();
                                                    self.prefs.router_fast_model = info.default_model.to_string();
                                                    self.save_prefs();
                                                }
                                            }
                                        });
                                    let fast_hint = providers::provider(&self.prefs.router_fast_provider).default_model;
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.router_fast_model)
                                                .desired_width(280.0)
                                                .hint_text(fast_hint),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                });
                                let fast_pop = providers::popular_models(&self.prefs.router_fast_provider);
                                if !fast_pop.is_empty() {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for &m in fast_pop {
                                            let active = self.prefs.router_fast_model.trim() == m;
                                            if ui.selectable_label(active, egui::RichText::new(m).size(11.0).monospace()).clicked() {
                                                self.prefs.router_fast_model = m.to_string();
                                                self.save_prefs();
                                            }
                                        }
                                    });
                                }

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);

                                // 2. Balanced Tier
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "2. Balanced Coding Tier (Leave empty to use primary LLM)",
                                        "2. Palier Balanced / Code Standard (Laisser vide pour utiliser le LLM principal)",
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(TEXT),
                                );
                                ui.add_space(6.0);
                                let bal_label = if self.prefs.router_balanced_provider.trim().is_empty() {
                                    self.tr("Use Primary LLM", "Utiliser le LLM principal")
                                } else {
                                    providers::provider(&self.prefs.router_balanced_provider).label.to_string()
                                };
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("router-bal-provider")
                                        .width(190.0)
                                        .selected_text(bal_label)
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    self.prefs.router_balanced_provider.is_empty(),
                                                    self.tr("Use Primary LLM", "Utiliser le LLM principal"),
                                                )
                                                .clicked()
                                            {
                                                self.prefs.router_balanced_provider.clear();
                                                self.prefs.router_balanced_model.clear();
                                                self.save_prefs();
                                            }
                                            for info in providers::PROVIDERS {
                                                if ui
                                                    .selectable_label(
                                                        self.prefs.router_balanced_provider == info.id,
                                                        info.label,
                                                    )
                                                    .clicked()
                                                {
                                                    self.prefs.router_balanced_provider = info.id.to_string();
                                                    self.prefs.router_balanced_model = info.default_model.to_string();
                                                    self.save_prefs();
                                                }
                                            }
                                        });
                                    let bal_hint = if self.prefs.router_balanced_provider.is_empty() {
                                        self.llm.model()
                                    } else {
                                        providers::provider(&self.prefs.router_balanced_provider).default_model.to_string()
                                    };
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.router_balanced_model)
                                                .desired_width(280.0)
                                                .hint_text(bal_hint),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                });

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);

                                // 3. Deep Reasoning / Perf Tier
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "3. Deep Reasoning & Perf Tier (Architecture, Multi-file Refactoring, Security Audit)",
                                        "3. Palier Perf & Raisonnement Profond (Architecture, Refactoring complexe, Audit)",
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(GREEN),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("router-deep-provider")
                                        .width(190.0)
                                        .selected_text(providers::provider(&self.prefs.router_deep_provider).label)
                                        .show_ui(ui, |ui| {
                                            for info in providers::PROVIDERS {
                                                if ui
                                                    .selectable_label(
                                                        self.prefs.router_deep_provider == info.id,
                                                        info.label,
                                                    )
                                                    .clicked()
                                                {
                                                    self.prefs.router_deep_provider = info.id.to_string();
                                                    self.prefs.router_deep_model = info.default_model.to_string();
                                                    self.save_prefs();
                                                }
                                            }
                                        });
                                    let deep_hint = providers::provider(&self.prefs.router_deep_provider).default_model;
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.router_deep_model)
                                                .desired_width(280.0)
                                                .hint_text(deep_hint),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                });
                                let deep_pop = providers::popular_models(&self.prefs.router_deep_provider);
                                if !deep_pop.is_empty() {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for &m in deep_pop {
                                            let active = self.prefs.router_deep_model.trim() == m;
                                            if ui.selectable_label(active, egui::RichText::new(m).size(11.0).monospace()).clicked() {
                                                self.prefs.router_deep_model = m.to_string();
                                                self.save_prefs();
                                            }
                                        }
                                    });
                                }

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);

                                // 4. Vision Tier
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "4. Vision & Multimodal Tier (Used when screenshots/images are attached)",
                                        "4. Palier Vision & Multimodal (Utilisé quand une image/capture est jointe)",
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(TEXT),
                                );
                                ui.add_space(6.0);
                                let vis_label = if self.prefs.router_vision_provider.trim().is_empty() {
                                    self.tr("Use Primary LLM", "Utiliser le LLM principal")
                                } else {
                                    providers::provider(&self.prefs.router_vision_provider).label.to_string()
                                };
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("router-vis-provider")
                                        .width(190.0)
                                        .selected_text(vis_label)
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    self.prefs.router_vision_provider.is_empty(),
                                                    self.tr("Use Primary LLM", "Utiliser le LLM principal"),
                                                )
                                                .clicked()
                                            {
                                                self.prefs.router_vision_provider.clear();
                                                self.prefs.router_vision_model.clear();
                                                self.save_prefs();
                                            }
                                            for info in providers::PROVIDERS {
                                                if ui
                                                    .selectable_label(
                                                        self.prefs.router_vision_provider == info.id,
                                                        info.label,
                                                    )
                                                    .clicked()
                                                {
                                                    self.prefs.router_vision_provider = info.id.to_string();
                                                    self.prefs.router_vision_model = info.default_model.to_string();
                                                    self.save_prefs();
                                                }
                                            }
                                        });
                                    let vis_hint = if self.prefs.router_vision_provider.is_empty() {
                                        self.llm.model()
                                    } else {
                                        providers::provider(&self.prefs.router_vision_provider).default_model.to_string()
                                    };
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.router_vision_model)
                                                .desired_width(280.0)
                                                .hint_text(vis_hint),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                });
                            });
                    }
                    3 => {
                        ui.label(
                            egui::RichText::new(self.tr("Context Condenser", "Condenseur de contexte"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Compress old conversation turns into a structured 6-section <compressed_session_state> and truncate bulky tool outputs.",
                                "Compresse les anciens échanges en un état technique structuré (<compressed_session_state>) en 6 sections et tronque les sorties d'outils.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.horizontal(|ui| {
                                    let mut enabled = self.prefs.condenser_enabled;
                                    if Self::toggle_switch(ui, &mut enabled) {
                                        self.prefs.condenser_enabled = enabled;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Enable automatic context condensation",
                                            "Activer la condensation automatique du contexte",
                                        ))
                                        .font(theme::semibold(13.5))
                                        .color(TEXT),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let mut use_llm = self.prefs.condenser_use_llm;
                                    if Self::toggle_switch(ui, &mut use_llm) {
                                        self.prefs.condenser_use_llm = use_llm;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Use AI Summarizer (<compressed_session_state> anti-loop engineering summary)",
                                            "Utiliser le résumeur IA (<compressed_session_state> avec journal des fichiers & anti-boucle)",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Auto-compact trigger: 90% of the full model context window (unlimited output tokens)",
                                            "Déclenchement auto : à 90 % de la fenêtre de contexte complète du modèle (aucune limite de tokens en sortie)",
                                        ))
                                        .size(12.5)
                                        .color(GOLD),
                                    );
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Recent messages kept verbatim:",
                                            "Messages récents conservés intacts :",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                    let mut tail = self.prefs.condenser_keep_tail.max(4);
                                    if ui
                                        .add(egui::Slider::new(&mut tail, 4..=60).suffix(" msgs"))
                                        .changed()
                                    {
                                        self.prefs.condenser_keep_tail = tail;
                                        self.save_prefs();
                                    }
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Max chars per tool output in history:",
                                            "Caractères max par sortie d'outil :",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                    let mut max_chars = self.prefs.condenser_max_tool_chars.max(500);
                                    if ui
                                        .add(egui::Slider::new(&mut max_chars, 500..=32000).suffix(" chars"))
                                        .changed()
                                    {
                                        self.prefs.condenser_max_tool_chars = max_chars;
                                        self.save_prefs();
                                    }
                                });
                            });
                    }
                    4 => {
                        ui.label(
                            egui::RichText::new(self.tr("Agent Context & Adaptive Prompt", "Contexte & System Prompt Adaptatif"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Dynamic 5-layer system prompt (Identity, Workspace Stack, MCP Tool Hierarchy, Lazy Skills, and Guardrails).",
                                "Prompt système adaptatif en 5 couches (Identité, Stack du projet, Hiérarchie MCP, Skills à la demande et Garde-fous).",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.horizontal(|ui| {
                                    let mut adaptive = self.prefs.adaptive_prompt_enabled;
                                    if Self::toggle_switch(ui, &mut adaptive) {
                                        self.prefs.adaptive_prompt_enabled = adaptive;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Enable 5-Layer Adaptive System Prompt (Skills, MCP, Git & Stack probe)",
                                            "Activer le System Prompt Adaptatif en 5 couches (Skills, MCP, Git & détection de stack)",
                                        ))
                                        .font(theme::semibold(13.5))
                                        .color(TEXT),
                                    );
                                });
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Custom Core Identity Override (leave empty for default MashFlow identity)",
                                            "Remplacement de l'identité de base (laisser vide par défaut)",
                                        ))
                                        .font(theme::semibold(13.0))
                                        .color(TEXT),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .small_button(self.tr("Reset to default", "Réinitialiser"))
                                            .clicked()
                                        {
                                            self.prefs.custom_system_prompt.clear();
                                            self.save_prefs();
                                        }
                                    });
                                });
                                ui.add_space(6.0);
                                let default_preview = crate::engine::system_prompt(std::path::Path::new("."));
                                if ui
                                    .add(
                                        egui::TextEdit::multiline(&mut self.prefs.custom_system_prompt)
                                            .desired_rows(6)
                                            .desired_width(f32::INFINITY)
                                            .hint_text(default_preview),
                                    )
                                    .changed()
                                {
                                    self.save_prefs();
                                }
                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Global Instructions (appended to every system prompt)",
                                        "Instructions globales (ajoutées à chaque prompt système)",
                                    ))
                                    .font(theme::semibold(13.0))
                                    .color(TEXT),
                                );
                                ui.add_space(6.0);
                                let global_hint = self.tr(
                                    "e.g., Always respond in French. Prefer clean, modular Rust and TypeScript code...",
                                    "ex: Réponds toujours en français. Privilégie un code modulaire et typé...",
                                );
                                if ui
                                    .add(
                                        egui::TextEdit::multiline(&mut self.prefs.global_instructions)
                                            .desired_rows(5)
                                            .desired_width(f32::INFINITY)
                                            .hint_text(global_hint),
                                    )
                                    .changed()
                                {
                                    self.save_prefs();
                                }
                            });
                    }
                    5 => {
                        ui.label(
                            egui::RichText::new(self.tr("Verification & Security Guardrails", "Vérification & Garde-fous de sécurité"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Protect your machine and workspace with built-in security policies and self-verification.",
                                "Protégez votre machine et vos projets grâce aux politiques de sécurité intégrées et à l'auto-vérification.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                let mut block_cmd = self.prefs.block_dangerous_commands;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut block_cmd) {
                                        self.prefs.block_dangerous_commands = block_cmd;
                                        self.save_prefs();
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Block destructive shell commands",
                                                "Bloquer les commandes shell destructrices",
                                            ))
                                            .font(theme::semibold(13.5))
                                            .color(TEXT),
                                        );
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Prevents rm -rf /, disk formatting, fork bombs, and system shutdown commands.",
                                                "Empêche rm -rf /, le formatage de disque, les fork bombs et l'arrêt système.",
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                });
                                ui.add_space(12.0);
                                let mut restrict_ws = self.prefs.restrict_to_workspace;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut restrict_ws) {
                                        self.prefs.restrict_to_workspace = restrict_ws;
                                        self.save_prefs();
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Restrict file writes to active project workspace",
                                                "Restreindre l'écriture de fichiers au dossier du projet actif",
                                            ))
                                            .font(theme::semibold(13.5))
                                            .color(TEXT),
                                        );
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Blocks write_file / edit_file from modifying files outside the project directory. (.MashFlow is hidden from the file tools; terminal commands still run with your Windows user privileges.)",
                                                "Empêche write_file / edit_file de modifier des fichiers hors du projet. (.MashFlow est inaccessible aux outils fichiers ; le terminal s'exécute avec vos privilèges utilisateur.)",
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                });
                                ui.add_space(12.0);
                                let mut critic = self.prefs.critic_enabled;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut critic) {
                                        self.prefs.critic_enabled = critic;
                                        self.save_prefs();
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Enable self-verification & test check prompt",
                                                "Activer l'auto-vérification avant la fin d'une tâche",
                                            ))
                                            .font(theme::semibold(13.5))
                                            .color(TEXT),
                                        );
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Instructs the agent to verify compilation, edge cases, and security before concluding.",
                                                "Demande à l'agent de vérifier la compilation, les cas limites et la sécurité avant de conclure.",
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                });
                                ui.add_space(12.0);
                                let mut refine = self.prefs.iterative_refinement;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut refine) {
                                        self.prefs.iterative_refinement = refine;
                                        self.save_prefs();
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Iterative refinement on tool errors",
                                                "Raffinement itératif en cas d'erreur d'outil",
                                            ))
                                            .font(theme::semibold(13.5))
                                            .color(TEXT),
                                        );
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Encourages the agent to diagnose and fix command/edit errors automatically.",
                                                "Encourage l'agent à diagnostiquer et corriger automatiquement les erreurs de commande ou d'édition.",
                                            ))
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                });
                            });
                    }
                    6 => {
                        ui.label(
                            egui::RichText::new(self.tr("Application Preferences", "Préférences de l'application"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Configure interface language, onboarding cards, Git author identity, and local storage.",
                                "Configurez la langue de l'interface, la carte de démarrage, l'identité Git et le stockage local.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Interface Language", "Langue de l'interface"))
                                        .font(theme::semibold(13.5))
                                        .color(TEXT),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    for (code, label) in [
                                        ("auto", self.tr("System Default", "Par défaut (Système)")),
                                        ("fr", "Français".to_string()),
                                        ("en", "English".to_string()),
                                    ] {
                                        let active = self.prefs.language == code
                                            || (self.prefs.language.is_empty() && code == "auto");
                                        if ui.selectable_label(active, label).clicked() {
                                            self.prefs.language = code.to_string();
                                            self.i18n.set_preference(code);
                                            self.save_prefs();
                                        }
                                    }
                                });

                                ui.add_space(14.0);
                                let mut show_onb = self.prefs.show_onboarding;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut show_onb) {
                                        self.prefs.show_onboarding = show_onb;
                                        self.save_prefs();
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Show 'Getting started' checklist in sidebar",
                                            "Afficher la carte 'Premiers pas' dans la barre latérale",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Git Author Identity", "Identité Git"))
                                        .font(theme::semibold(13.5))
                                        .color(TEXT),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(self.tr("Name:", "Nom :")).size(12.5).color(MUTED));
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.git_user_name)
                                                .desired_width(220.0)
                                                .hint_text("MashFlow User"),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                    ui.add_space(12.0);
                                    ui.label(egui::RichText::new("Email:").size(12.5).color(MUTED));
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.prefs.git_user_email)
                                                .desired_width(240.0)
                                                .hint_text("user@example.com"),
                                        )
                                        .changed()
                                    {
                                        self.save_prefs();
                                    }
                                });

                                ui.add_space(14.0);
                                ui.separator();
                                ui.add_space(10.0);
                                for (label, value) in [
                                    (self.tr("Version", "Version"), env!("CARGO_PKG_VERSION").to_string()),
                                    (
                                        self.tr("Data folder", "Dossier de données"),
                                        store::data_dir().display().to_string(),
                                    ),
                                    (
                                        self.tr("Projects", "Projets"),
                                        self.project_groups().len().to_string(),
                                    ),
                                    (
                                        self.tr("Conversations", "Conversations"),
                                        self.conversations.len().to_string(),
                                    ),
                                ] {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(label).size(12.5).color(MUTED));
                                        ui.label(egui::RichText::new(value).size(12.5).color(TEXT_SOFT));
                                    });
                                    ui.add_space(4.0);
                                }
                                ui.add_space(8.0);
                                if ui.button(self.tr("Open data folder", "Ouvrir le dossier de données")).clicked() {
                                    let _ = std::process::Command::new("explorer").arg(store::data_dir()).spawn();
                                }
                            });

                        ui.add_space(16.0);

                        // ── Auto-Updater Card (https://github.com/MyMasha/mashflow, branch main) ──
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Auto-Updater (GitHub · main)",
                                            "Mises à jour automatiques (Auto-Updater · main)",
                                        ))
                                        .font(theme::semibold(14.5))
                                        .color(TEXT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .link(
                                                    egui::RichText::new(
                                                        "↗ github.com/MyMasha/mashflow (main)",
                                                    )
                                                    .size(11.5)
                                                    .color(GOLD),
                                                )
                                                .clicked()
                                            {
                                                self.ctx.open_url(egui::OpenUrl::new_tab(
                                                    "https://github.com/MyMasha/mashflow/tree/main",
                                                ));
                                            }
                                        },
                                    );
                                });
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Checks https://github.com/MyMasha/mashflow (branch main) and updates MashFlow automatically.",
                                        "Vérifie le dépôt https://github.com/MyMasha/mashflow (branche main) et met à jour MashFlow en un clic ou automatiquement au démarrage.",
                                    ))
                                    .size(12.0)
                                    .color(MUTED),
                                );
                                ui.add_space(10.0);

                                let mut auto_chk = self.updater.auto_check;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut auto_chk) {
                                        self.updater.auto_check = auto_chk;
                                        let _ = crate::updater::save_settings(&self.updater);
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Automatically check for updates on startup (branch main)",
                                            "Vérifier automatiquement les mises à jour au démarrage (branche main)",
                                        ))
                                        .size(13.0)
                                        .color(TEXT),
                                    );
                                });
                                ui.add_space(6.0);
                                let mut auto_inst = self.updater.auto_install;
                                ui.horizontal(|ui| {
                                    if Self::toggle_switch(ui, &mut auto_inst) {
                                        self.updater.auto_install = auto_inst;
                                        let _ = crate::updater::save_settings(&self.updater);
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "Automatically install updates and restart when available",
                                            "Installer et redémarrer automatiquement dès qu'une mise à jour est disponible",
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SOFT),
                                    );
                                });

                                ui.add_space(12.0);
                                if self.updater_checking {
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(13.0).color(GOLD));
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Checking MyMasha/mashflow (main)…",
                                                "Vérification de MyMasha/mashflow (branche main)…",
                                            ))
                                            .size(12.5)
                                            .color(GOLD),
                                        );
                                    });
                                } else if self.updater_installing {
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Spinner::new().size(13.0).color(GOLD));
                                        ui.label(
                                            egui::RichText::new(self.tr(
                                                "Downloading & installing update from main…",
                                                "Téléchargement et installation de la mise à jour depuis main…",
                                            ))
                                            .size(12.5)
                                            .color(GOLD),
                                        );
                                    });
                                } else if let Some(ref err) = self.updater_error.clone() {
                                    ui.label(
                                        egui::RichText::new(format!("⚠ {err}"))
                                            .size(12.0)
                                            .color(RED),
                                    );
                                    ui.add_space(4.0);
                                    if ui
                                        .small_button(self.tr(
                                            "Configure GitHub / Organization key →",
                                            "Configurer la clé API GitHub / Organisation →",
                                        ))
                                        .clicked()
                                    {
                                        self.settings_section = 9;
                                    }
                                } else if let Some(ref info) = self.updater_last_check {
                                    let status_col = if info.update_available { GOLD } else { GREEN };
                                    let status_txt = if info.update_available {
                                        self.tr(
                                            &format!(
                                                "⬆ Update available on {}/{} ({}) — {}",
                                                info.repo, info.branch, info.short_sha, info.commit_message
                                            ),
                                            &format!(
                                                "⬆ Mise à jour disponible sur {}/{} ({}) — {}",
                                                info.repo, info.branch, info.short_sha, info.commit_message
                                            ),
                                        )
                                    } else {
                                        self.tr(
                                            &format!(
                                                "✓ Up to date with {}/{} (commit {} · {})",
                                                info.repo, info.branch, info.short_sha, info.commit_message
                                            ),
                                            &format!(
                                                "✓ À jour avec {}/{} (commit {} · {})",
                                                info.repo, info.branch, info.short_sha, info.commit_message
                                            ),
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(status_txt)
                                            .font(theme::semibold(12.5))
                                            .color(status_col),
                                    );
                                }

                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    let busy = self.updater_checking || self.updater_installing;
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new(self.tr(
                                                "↻ Check for updates",
                                                "↻ Vérifier les mises à jour",
                                            )),
                                        )
                                        .clicked()
                                    {
                                        self.trigger_update_check(true);
                                    }
                                    let has_update = self
                                        .updater_last_check
                                        .as_ref()
                                        .is_some_and(|u| u.update_available);
                                    let install_lbl = if has_update {
                                        self.tr(
                                            "⬆ Update now from main",
                                            "⬆ Mettre à jour maintenant (main)",
                                        )
                                    } else {
                                        self.tr(
                                            "⬇ Force reinstall from main",
                                            "⬇ Forcer la mise à jour depuis main",
                                        )
                                    };
                                    let btn = egui::Button::new(
                                        egui::RichText::new(install_lbl).color(if has_update {
                                            BASE
                                        } else {
                                            TEXT
                                        }),
                                    )
                                    .fill(if has_update { GOLD } else { SURFACE_RAISED });
                                    if ui
                                        .add_enabled(
                                            !busy && self.updater_last_check.is_some(),
                                            btn,
                                        )
                                        .clicked()
                                    {
                                        self.trigger_apply_update();
                                    }
                                });
                            });
                    }
                    7 => {
                        ui.label(
                            egui::RichText::new(self.tr("Secrets & API Keys", "Secrets & Clés API"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "All secrets are encrypted at rest with Fernet (AES-128-CBC + HMAC-SHA256) and automatically redacted from command outputs.",
                                "Tous les secrets sont chiffrés sur le disque avec Fernet (AES-128-CBC + HMAC-SHA256) et masqués dans les sorties de commandes.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.label(
                                    egui::RichText::new(self.tr("Provider API Keys", "Clés API des fournisseurs"))
                                        .font(theme::semibold(14.0))
                                        .color(TEXT),
                                );
                                ui.add_space(10.0);
                                let mut clear_provider: Option<&'static str> = None;
                                let mut edit_provider: Option<&'static str> = None;
                                for info in providers::PROVIDERS {
                                    let key = self
                                        .llm
                                        .providers
                                        .get(info.id)
                                        .map(|e| e.api_key.trim().to_string())
                                        .unwrap_or_default();
                                    let has_key = !key.is_empty();
                                    let suffix: String = key
                                        .chars()
                                        .rev()
                                        .take(4)
                                        .collect::<Vec<_>>()
                                        .into_iter()
                                        .rev()
                                        .collect();
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            egui::vec2(170.0, 22.0),
                                            egui::Label::new(
                                                egui::RichText::new(info.label).size(13.0).color(TEXT),
                                            ),
                                        );
                                        ui.label(
                                            egui::RichText::new(if has_key {
                                                format!("••••••••{suffix}")
                                            } else {
                                                self.tr("Not configured", "Non configurée")
                                            })
                                            .size(12.5)
                                            .monospace()
                                            .color(if has_key { GREEN } else { MUTED }),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if has_key
                                                && ui.small_button(self.tr("Clear", "Effacer")).clicked()
                                            {
                                                clear_provider = Some(info.id);
                                            }
                                            if ui.small_button(self.tr("Edit", "Modifier")).clicked() {
                                                edit_provider = Some(info.id);
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                                if let Some(id) = clear_provider {
                                    self.llm.entry_mut(id).api_key.clear();
                                    self.llm.save();
                                    self.settings_draft = self.llm.clone();
                                    if self.settings_provider == id {
                                        self.settings_api_key.clear();
                                    }
                                }
                                if let Some(id) = edit_provider {
                                    self.settings_provider = id.to_string();
                                    let e = self.settings_draft.entry_mut(id).clone();
                                    self.settings_api_key = e.api_key;
                                    self.settings_model = e.model;
                                    self.settings_base_url = e.base_url;
                                    self.settings_section = 1;
                                }
                            });

                        ui.add_space(16.0);
                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Custom Environment Secrets (injected into bash & MCP)",
                                        "Variables secrètes personnalisées (injectées dans bash & MCP)",
                                    ))
                                    .font(theme::semibold(14.0))
                                    .color(TEXT),
                                );
                                ui.add_space(10.0);
                                let mut remove_key: Option<String> = None;
                                for (k, v) in &self.prefs.custom_secrets {
                                    let suffix: String = v
                                        .chars()
                                        .rev()
                                        .take(3)
                                        .collect::<Vec<_>>()
                                        .into_iter()
                                        .rev()
                                        .collect();
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(k)
                                                .font(egui::FontId::monospace(12.5))
                                                .color(GOLD),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!("••••••{suffix}"))
                                                .monospace()
                                                .size(12.0)
                                                .color(MUTED),
                                        );
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button(self.tr("Delete", "Supprimer")).clicked() {
                                                remove_key = Some(k.clone());
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                                if let Some(k) = remove_key {
                                    self.prefs.custom_secrets.remove(&k);
                                    self.save_prefs();
                                }
                                ui.add_space(8.0);
                                let secret_hint = self.tr("Secret value...", "Valeur secrète...");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_secret_key)
                                            .desired_width(180.0)
                                            .hint_text("GITHUB_TOKEN"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_secret_value)
                                            .password(true)
                                            .desired_width(240.0)
                                            .hint_text(secret_hint),
                                    );
                                    if ui.button(self.tr("Add secret", "Ajouter")).clicked() {
                                        let k = self.new_secret_key.trim().to_string();
                                        let v = self.new_secret_value.trim().to_string();
                                        if !k.is_empty() && !v.is_empty() {
                                            self.prefs.custom_secrets.insert(k, v);
                                            self.new_secret_key.clear();
                                            self.new_secret_value.clear();
                                            self.save_prefs();
                                            self.toast(self.tr("Secret saved.", "Secret enregistré."), false);
                                        }
                                    }
                                });
                            });
                    }
                8 => {
                        ui.label(
                            egui::RichText::new(self.tr("MCP Tool Servers", "Serveurs d'outils MCP"))
                                .font(theme::semibold(20.0))
                                .color(TEXT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.tr(
                                "Model Context Protocol servers (Stdio, SSE & Streamable HTTP) hot-reload dynamically without restarting the app or AI.",
                                "Les serveurs Model Context Protocol (Stdio, SSE & Streamable HTTP) se rechargent à chaud sans relancer l'application ni l'IA.",
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        ui.add_space(18.0);

                        let mut config = crate::mcp::McpConfig::load();
                        let mut changed = false;

                        egui::Frame::NONE
                            .fill(SURFACE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(10.0)
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 38.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr("Configured Servers", "Serveurs configurés"))
                                            .font(theme::semibold(14.0))
                                            .color(TEXT),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .small_button(self.tr("📂 Open mcp.json", "📂 Ouvrir mcp.json"))
                                            .clicked()
                                        {
                                            let path = crate::mcp::McpConfig::path();
                                            if !path.exists() {
                                                let _ = config.save();
                                            }
                                            let _ = std::process::Command::new("explorer")
                                                .arg(format!("/select,{}", path.display()))
                                                .spawn();
                                        }
                                    });
                                });
                                ui.add_space(10.0);
                                if config.servers.is_empty() {
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "No MCP server configured yet. Add a command, SSE URL, or paste a JSON snippet below.",
                                            "Aucun serveur MCP configuré. Ajoutez une commande, une URL SSE ou collez un snippet JSON ci-dessous.",
                                        ))
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                } else {
                                    let names: Vec<String> = config.servers.keys().cloned().collect();
                                    let mut to_remove: Option<String> = None;
                                    for name in names {
                                        if let Some(srv) = config.servers.get_mut(&name) {
                                            ui.horizontal(|ui| {
                                                if Self::toggle_switch(ui, &mut srv.enabled) {
                                                    changed = true;
                                                }
                                                ui.label(
                                                    egui::RichText::new(&name)
                                                        .font(theme::semibold(13.0))
                                                        .color(TEXT),
                                                );
                                                ui.label(
                                                    egui::RichText::new(srv.display_target())
                                                        .size(12.0)
                                                        .monospace()
                                                        .color(if srv.effective_url().is_some() { GOLD } else { MUTED }),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .small_button(self.tr("Delete", "Supprimer"))
                                                            .clicked()
                                                        {
                                                            to_remove = Some(name.clone());
                                                        }
                                                    },
                                                );
                                            });
                                            ui.add_space(6.0);
                                        }
                                    }
                                    if let Some(rem) = to_remove {
                                        config.servers.remove(&rem);
                                        changed = true;
                                    }
                                }

                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Add MCP Server (Command, SSE/HTTP URL, or JSON snippet)",
                                        "Ajouter un serveur MCP (Commande, URL SSE/HTTP ou snippet JSON)",
                                    ))
                                    .font(theme::semibold(13.5))
                                    .color(TEXT),
                                );
                                ui.add_space(8.0);
                                let mcp_name_hint = self.tr("Name (e.g. Figma)", "Nom (ex: Figma)");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_name)
                                            .desired_width(120.0)
                                            .hint_text(mcp_name_hint),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_command)
                                            .desired_width(170.0)
                                            .hint_text("npx / uvx / https://mcp..."),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_mcp_args)
                                            .desired_width(220.0)
                                            .hint_text("args ou JSON {\"mcpServers\": ...}"),
                                    );
                                    if ui.button(self.tr("Add", "Ajouter")).clicked() {
                                        let name = self.new_mcp_name.trim().to_string();
                                        let cmd = self.new_mcp_command.trim().to_string();
                                        let raw_args = self.new_mcp_args.trim().to_string();
                                        let json_or_url_candidate = if cmd.starts_with('{')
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
                                        if let Some(snippet) = json_or_url_candidate {
                                            match config.import_json_or_url(&name, snippet) {
                                                Ok(_) => {
                                                    self.new_mcp_name.clear();
                                                    self.new_mcp_command.clear();
                                                    self.new_mcp_args.clear();
                                                    changed = true;
                                                }
                                                Err(err) => self.toast(err, true),
                                            }
                                        } else if !name.is_empty() && !cmd.is_empty() {
                                            let args: Vec<String> = raw_args
                                                .split_whitespace()
                                                .map(|s| s.to_string())
                                                .collect();
                                            config.servers.insert(
                                                name,
                                                crate::mcp::ServerConfig {
                                                    command: cmd,
                                                    args,
                                                    url: None,
                                                    headers: std::collections::BTreeMap::new(),
                                                    env: std::collections::BTreeMap::new(),
                                                    enabled: true,
                                                },
                                            );
                                            self.new_mcp_name.clear();
                                            self.new_mcp_command.clear();
                                            self.new_mcp_args.clear();
                                            changed = true;
                                        }
                                    }
                                });

                                ui.add_space(12.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.tr("Quick presets:", "Préréglages :"))
                                            .size(12.0)
                                            .color(MUTED),
                                    );
                                    if ui.small_button("+ Figma (SSE)").clicked() {
                                        config.servers.insert(
                                            "Figma".to_string(),
                                            crate::mcp::ServerConfig {
                                                command: String::new(),
                                                args: Vec::new(),
                                                url: Some("https://mcp.figma.com/mcp".to_string()),
                                                headers: std::collections::BTreeMap::new(),
                                                env: std::collections::BTreeMap::new(),
                                                enabled: true,
                                            },
                                        );
                                        changed = true;
                                    }
                                    for (preset_name, cmd, args) in [
                                        (
                                            "filesystem",
                                            "npx",
                                            vec!["-y", "@modelcontextprotocol/server-filesystem", "."],
                                        ),
                                        (
                                            "memory",
                                            "npx",
                                            vec!["-y", "@modelcontextprotocol/server-memory"],
                                        ),
                                        (
                                            "fetch",
                                            "uvx",
                                            vec!["mcp-server-fetch"],
                                        ),
                                    ] {
                                        if ui.small_button(format!("+ {preset_name}")).clicked() {
                                            config.servers.insert(
                                                preset_name.to_string(),
                                                crate::mcp::ServerConfig {
                                                    command: cmd.to_string(),
                                                    args: args.into_iter().map(String::from).collect(),
                                                    url: None,
                                                    headers: std::collections::BTreeMap::new(),
                                                    env: std::collections::BTreeMap::new(),
                                                    enabled: true,
                                                },
                                            );
                                            changed = true;
                                        }
                                    }
                                });
                            });

                        if changed {
                            if let Err(err) = config.save() {
                                self.toast(err, true);
                            } else {
                                self.toast(self.tr("MCP config saved (live reloaded).", "Configuration MCP enregistrée (rechargée à chaud)."), false);
                            }
                        }
                    }
                    9 => {
                        self.draw_github_settings(ui, max_w);
                    }
                    _ => {}
                }
                ui.add_space(32.0);
            });
    }
}
