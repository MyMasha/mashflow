use super::*;

impl DesktopApp {
    pub(super) fn draw_home(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.max_rect();
        let (hdr_rect, _) = ui.allocate_exact_size(
            egui::vec2(full_rect.width(), 38.0),
            egui::Sense::hover(),
        );
        let toggle_rect = egui::Rect::from_center_size(
            egui::pos2(hdr_rect.right() - 22.0, hdr_rect.center().y),
            egui::vec2(28.0, 26.0),
        );
        let toggle_resp = ui
            .interact(
                toggle_rect,
                egui::Id::new("home-right-panel-toggle"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Toggle Browser & File Explorer panel",
                "Afficher / masquer le panneau Explorateur & Outils",
            ));
        if toggle_resp.hovered() || self.context_open {
            ui.painter().rect_filled(toggle_rect, 6.0, SURFACE_RAISED);
        }
        theme::sidebar_toggle(
            ui.painter(),
            egui::Rect::from_center_size(toggle_rect.center(), egui::vec2(15.0, 15.0)),
            if self.context_open { GOLD } else { TEXT_SOFT },
        );
        if toggle_resp.clicked() {
            let next = !self.context_open;
            self.set_right_panel_open(next, true);
        }

        let target_width = (ui.available_width() - 64.0).clamp(320.0, 680.0);
        let target_left = ui.cursor().left() + (ui.available_width() - target_width) / 2.0;
        let base_top_space = (ui.available_height() * 0.28).max(52.0);
        let target_top = ui.cursor().top() + base_top_space;

        let (anim_left, anim_top, anim_width) = if let Some((from_rect, started)) = self.home_enter_from {
            let raw_t = (started.elapsed().as_secs_f32() / 0.32).clamp(0.0, 1.0);
            let t = theme::ease_out_cubic(raw_t);
            if raw_t < 1.0 {
                ui.ctx().request_repaint();
            } else {
                self.home_enter_from = None;
            }
            let from_top = (from_rect.top() - 32.0).max(ui.cursor().top() + 16.0);
            (
                from_rect.left() + (target_left - from_rect.left()) * t,
                from_top + (target_top - from_top) * t,
                from_rect.width() + (target_width - from_rect.width()) * t,
            )
        } else {
            let raw_t = (self.screen_anim_start.elapsed().as_secs_f32() / 0.22).clamp(0.0, 1.0);
            let t = theme::ease_out_cubic(raw_t);
            if raw_t < 1.0 {
                ui.ctx().request_repaint();
            }
            (target_left, target_top + (1.0 - t) * 18.0, target_width)
        };

        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2(anim_left, anim_top),
                    egui::vec2(anim_width, (ui.max_rect().bottom() - anim_top).max(160.0)),
                ))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.draw_home_into(&mut content, anim_width);
    }

    pub(super) fn draw_home_into(&mut self, ui: &mut egui::Ui, width: f32) {
        // ── Project Selector Pill above the Composer Card (Image 1 & Image 2 reference) ──
        let has_active_ws = self
            .selected_workspace
            .as_ref()
            .is_some_and(|w| !crate::model::is_internal_sandbox_workspace(&w.path));
        let active_ws_label = self
            .selected_workspace
            .as_ref()
            .filter(|w| !crate::model::is_internal_sandbox_workspace(&w.path))
            .map(|w| w.name.clone())
            .unwrap_or_else(|| self.tr("No Project", "Aucun projet"));
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let font = egui::FontId::proportional(12.5);
            let galley = ui
                .painter()
                .layout_no_wrap(active_ws_label.clone(), font, TEXT_SOFT);
            let (ws_hdr_rect, ws_hdr_resp) = ui.allocate_exact_size(
                egui::vec2(galley.size().x + 42.0, 26.0),
                egui::Sense::click(),
            );
            let ws_hdr_resp = ws_hdr_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr(
                    "Choose active project folder",
                    "Choisir le dossier de projet actif",
                ));
            let ws_t = theme::animate_hover(
                ui.ctx(),
                egui::Id::new("home-ws-hdr-hover"),
                ws_hdr_resp.hovered() || self.project_menu_open.is_some(),
            );
            if ws_t > 0.01 {
                ui.painter().rect_filled(
                    ws_hdr_rect,
                    6.0,
                    SURFACE_RAISED.gamma_multiply(ws_t),
                );
            }
            let folder_icon_rect = egui::Rect::from_center_size(
                egui::pos2(ws_hdr_rect.left() + 11.0, ws_hdr_rect.center().y),
                egui::vec2(14.0, 14.0),
            );
            if has_active_ws {
                theme::folder(
                    ui.painter(),
                    folder_icon_rect,
                    theme::lerp_color(MUTED, TEXT, ws_t),
                    false,
                );
            } else {
                theme::folder_off(
                    ui.painter(),
                    folder_icon_rect,
                    theme::lerp_color(MUTED, TEXT, ws_t),
                );
            }
            ui.painter().galley(
                egui::pos2(
                    ws_hdr_rect.left() + 23.0,
                    ws_hdr_rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                theme::lerp_color(TEXT_SOFT, TEXT, ws_t),
            );
            theme::chevron(
                ui.painter(),
                egui::pos2(
                    ws_hdr_rect.right() - 10.0,
                    ws_hdr_rect.center().y + ws_t * 0.8,
                ),
                7.5,
                theme::lerp_color(MUTED, TEXT, ws_t),
                theme::Chevron::Down,
            );
            if ws_hdr_resp.clicked() {
                self.open_project_menu(ws_hdr_rect.left_bottom() + egui::vec2(0.0, 4.0), None);
            }
        });
        ui.add_space(6.0);

        self.draw_slash_popup_and_btw(ui, true, width);
        let id = egui::Id::new("composer");
        let focused = ui.memory(|m| m.has_focus(id));
        let focus_t = theme::animate_hover(
            ui.ctx(),
            egui::Id::new("home-composer-focus"),
            focused,
        );
        let card_border_col = theme::lerp_color(BORDER, BORDER_STRONG, focus_t);
        let frame = egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0 + 0.3 * focus_t, card_border_col))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(16, 14));
        let frame_resp = frame.show(ui, |ui| {
            ui.set_width(width - 32.0);
            self.draw_composer_image_strip(ui, true);
            let enter = if focused && !ui.input(|i| i.modifiers.shift) {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            } else {
                false
            };
            let hint = self.tr(
                "Ask anything, @ to mention, / for actions",
                "Ask anything, @ to mention, / for actions",
            );
            let home_font = egui::FontId::proportional(HOME_INPUT_FONT_SIZE);
            let home_wrap_w = (width - 32.0).max(120.0);
            let home_text_px =
                wrapped_text_height(ui, &self.composer, home_font.clone(), home_wrap_w);
            let home_edit = egui::TextEdit::multiline(&mut self.composer)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(hint).color(DIM))
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .font(home_font);
            if home_text_px > HOME_INPUT_MAX_LINES * HOME_INPUT_LINE_H {
                egui::ScrollArea::vertical()
                    .id_salt("home-input-scroll")
                    .auto_shrink([false, false])
                    .max_height(HOME_INPUT_MAX_LINES * HOME_INPUT_LINE_H)
                    .show(ui, |ui| {
                        ui.add(home_edit);
                    });
            } else {
                ui.add(home_edit);
            }
            ui.add_space(8.0);
            let can_send = (!self.composer.trim().is_empty() || !self.current_images().is_empty())
                && !self.is_creating;
            let actions = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(actions, 30.0), egui::Sense::hover());

            // ── Left controls: `+`, `<Model> ⌃`, and subtle `✨` Enhance ──
            let add_rect = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 12.0, rect.center().y),
                egui::vec2(26.0, 26.0),
            );
            let add_resp = ui
                .interact(add_rect, egui::Id::new("home-add"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr(
                    "Attach files or share a folder (+)",
                    "Joindre des fichiers ou partager un dossier (+)",
                ));
            let add_t = theme::animate_hover(
                ui.ctx(),
                egui::Id::new("home-add-hover"),
                add_resp.hovered() || self.composer_menu_open.is_some(),
            );
            if add_t > 0.01 {
                ui.painter().rect_filled(
                    add_rect,
                    6.0,
                    SURFACE_RAISED.gamma_multiply(add_t),
                );
            }
            theme::plus(
                ui.painter(),
                add_rect,
                theme::lerp_color(MUTED, TEXT, add_t),
                11.5 + add_t * 1.0,
            );
            if add_resp.clicked() {
                if self.composer_menu_open.is_some() {
                    self.composer_menu_open = None;
                } else {
                    self.composer_menu_open = Some(add_rect.left_top());
                }
            }
            self.draw_composer_plus_menu(ui.ctx(), add_rect);

            let model_rect = self.draw_model_selector_pill(
                ui,
                "home-model-pill",
                add_rect.right() + 6.0,
                rect.center().y,
            );
            let effort_rect = self.draw_effort_selector_pill(
                ui,
                "home-effort-pill",
                model_rect.right() + 4.0,
                rect.center().y,
            );

            let enh_label = if self.is_enhancing(true) {
                self.tr("✨ ...", "✨ ...")
            } else {
                "✨".to_string()
            };
            let enh_galley = ui.painter().layout_no_wrap(
                enh_label,
                egui::FontId::proportional(12.5),
                if self.is_enhancing(true) { GOLD } else { MUTED },
            );
            let enh_rect = egui::Rect::from_center_size(
                egui::pos2(effort_rect.right() + 16.0, rect.center().y),
                egui::vec2(26.0, 24.0),
            );
            let enh_resp = ui
                .interact(enh_rect, egui::Id::new("home-enhance"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr(
                    "Rewrite & enrich your prompt with AI before sending",
                    "Réécrire et enrichir votre prompt avec l'IA avant l'envoi",
                ));
            let enh_t = theme::animate_hover(
                ui.ctx(),
                egui::Id::new("home-enh-hover"),
                enh_resp.hovered() || self.is_enhancing(true),
            );
            if enh_t > 0.01 {
                ui.painter().rect_filled(
                    enh_rect,
                    6.0,
                    SURFACE_RAISED.gamma_multiply(enh_t),
                );
            }
            ui.painter().galley(
                egui::pos2(
                    enh_rect.center().x - enh_galley.size().x / 2.0,
                    enh_rect.center().y - enh_galley.size().y / 2.0,
                ),
                enh_galley,
                theme::lerp_color(MUTED, GOLD, enh_t),
            );
            if enh_resp.clicked() && !self.is_enhancing(true) {
                self.trigger_enhance_prompt(true);
            }

            // ── Right controls: `🛡 Mode ⌃`, `🎤` Mic, and circular `→` Send ──
            let send_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 14.0, rect.center().y),
                egui::vec2(28.0, 28.0),
            );
            if self.is_creating {
                theme::spinner(
                    ui.painter(),
                    send_rect.center(),
                    10.0,
                    GOLD,
                    ui.input(|i| i.time),
                );
            } else {
                let send_resp = ui
                    .interact(send_rect, egui::Id::new("send"), egui::Sense::click())
                    .on_hover_cursor(if can_send {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::Default
                    });
                let send_t = theme::animate_hover(
                    ui.ctx(),
                    egui::Id::new("home-send-hover"),
                    can_send && send_resp.hovered(),
                );
                let bg_fill = if can_send {
                    theme::lerp_color(SURFACE_RAISED, BORDER_STRONG, send_t)
                } else {
                    SURFACE_RAISED
                };
                let fg_col = if can_send {
                    theme::lerp_color(TEXT_SOFT, TEXT, send_t)
                } else {
                    DIM
                };
                let radius = 13.5 + 1.2 * send_t;
                ui.painter().circle_filled(send_rect.center(), radius, bg_fill);
                if can_send {
                    ui.painter().circle_stroke(
                        send_rect.center(),
                        radius,
                        egui::Stroke::new(1.0, theme::lerp_color(BORDER_STRONG, TEXT_SOFT, send_t * 0.5)),
                    );
                }
                let arrow_c = egui::pos2(send_rect.center().x + 1.5 * send_t, send_rect.center().y);
                let stroke = egui::Stroke::new(1.8, fg_col);
                ui.painter().line_segment(
                    [egui::pos2(arrow_c.x - 4.5, arrow_c.y), egui::pos2(arrow_c.x + 4.0, arrow_c.y)],
                    stroke,
                );
                ui.painter().line_segment(
                    [egui::pos2(arrow_c.x + 0.5, arrow_c.y - 3.8), egui::pos2(arrow_c.x + 4.5, arrow_c.y)],
                    stroke,
                );
                ui.painter().line_segment(
                    [egui::pos2(arrow_c.x + 0.5, arrow_c.y + 3.8), egui::pos2(arrow_c.x + 4.5, arrow_c.y)],
                    stroke,
                );
                let send_clicked = send_resp.clicked();
                send_resp.on_hover_text(self.t("CHAT_INTERFACE$TOOLTIP_SEND_MESSAGE"));
                if send_clicked && can_send {
                    self.submit();
                }
            }

            let mic_rect = egui::Rect::from_center_size(
                egui::pos2(send_rect.left() - 18.0, rect.center().y),
                egui::vec2(26.0, 26.0),
            );
            let mic_resp = ui
                .interact(mic_rect, egui::Id::new("home-mic"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if self.listening {
                    self.tr("Stop voice dictation", "Arrêter la dictée vocale")
                } else {
                    self.tr("Voice dictation (Speech-to-Text)", "Dictée vocale (Speech-to-Text)")
                });
            let mic_t = theme::animate_hover(
                ui.ctx(),
                egui::Id::new("home-mic-hover"),
                mic_resp.hovered(),
            );
            if self.listening {
                let pulse = ((ui.input(|i| i.time) * 6.0).sin() as f32 * 0.5 + 0.5) * 3.0;
                ui.painter().circle_filled(
                    mic_rect.center(),
                    13.0 + pulse,
                    egui::Color32::from_rgba_unmultiplied(0xE5, 0x48, 0x4D, 50),
                );
            } else if mic_t > 0.01 {
                ui.painter().rect_filled(
                    mic_rect,
                    6.0,
                    SURFACE_RAISED.gamma_multiply(mic_t),
                );
            }
            theme::mic(
                ui.painter(),
                mic_rect.center(),
                13.0,
                if self.listening {
                    RED
                } else {
                    theme::lerp_color(MUTED, TEXT, mic_t)
                },
            );
            if mic_resp.clicked() {
                self.toggle_speech(true);
            }

            let _ = self.draw_mode_selector_pill(
                ui,
                "home-mode-pill",
                mic_rect.left() - 6.0,
                rect.center().y,
            );

            if enter && can_send {
                let slash_items = self.matching_slash_items(&self.composer);
                if !slash_items.is_empty() {
                    let idx = self.slash_selected_idx.min(slash_items.len() - 1);
                    let (cmd, _, _, fill_only) = &slash_items[idx];
                    if *fill_only
                        && self.composer.trim().to_ascii_lowercase() != cmd.to_ascii_lowercase()
                    {
                        self.composer = format!("{cmd} ");
                    } else if *fill_only {
                        self.composer = format!("{cmd} ");
                    } else {
                        self.try_execute_slash_command(cmd, true);
                    }
                } else {
                    self.submit();
                }
            }
        });
        self.last_composer_rect = Some(frame_resp.response.rect);

        // ── Recessed Lower Tray directly underneath the Composer Card (Image 2 reference, neutral dark palette) ──
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let ws_mode_lbl = if self.selected_workspace.is_some() {
                        self.tr("💻 Local Workspace ⌄", "💻 Local Workspace ⌄")
                    } else {
                        self.tr("💻 Local Workspace (VM) ⌄", "💻 Local Workspace (VM) ⌄")
                    };
                    let ws_mode_resp = ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(ws_mode_lbl).size(11.5).color(MUTED),
                            )
                            .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(self.tr(
                            "Switch or configure project workspace",
                            "Changer ou configurer le dossier de projet",
                        ));
                    if ws_mode_resp.clicked() {
                        if self.project_menu_open.is_some() {
                            self.project_menu_open = None;
                            self.project_submenu = None;
                        } else {
                            self.open_project_menu(
                                ws_mode_resp.rect.left_bottom() + egui::vec2(0.0, 4.0),
                                None,
                            );
                        }
                    }

                    let branch_lbl = self.tr("⑂ Select branch ⌄", "⑂ Select branch ⌄");
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(branch_lbl).size(11.5).color(MUTED),
                            )
                            .frame(false),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(self.tr(
                            "Open File Explorer / Review panel",
                            "Ouvrir le panneau Fichiers / Revue Git",
                        ))
                        .clicked()
                    {
                        self.set_right_panel_open(true, true);
                        self.right_panel_tab = RightPanelTab::Files;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!(
                                        "🛠 {}",
                                        self.tr("Tools", "Outils")
                                    ))
                                    .size(11.5)
                                    .color(MUTED),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.tools_dialog = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!("🧩 {}", self.t("LAUNCH$PLUGINS")))
                                        .size(11.5)
                                        .color(MUTED),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.plugins_dialog = true;
                        }
                    });
                });
            });
        if false {
            // Keep quick-pill & automation card helpers linked for the Automations view
            let _ = self.workspace_pill(ui, "", false);
            let _ = self.action_pill(ui, "", HomePillIcon::Plugin);
            let _ = self.action_pill(ui, "", HomePillIcon::Tools);
            self.draw_recommended_automations(ui, width);
        }
        self.draw_automation_dialog(ui.ctx());
    }

    pub(super) fn action_pill(&mut self, ui: &mut egui::Ui, label: &str, icon: HomePillIcon) -> bool {
        let font = egui::FontId::proportional(14.0);
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
        let width = galley.size().x + 44.0;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            15.0,
            if response.hovered() {
                SURFACE_RAISED
            } else {
                SURFACE
            },
        );
        ui.painter().rect_stroke(
            rect,
            15.0,
            egui::Stroke::new(1.0, BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 15.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        match icon {
            HomePillIcon::Plugin => {
                egui::Image::new(egui::include_image!("../../../../assets/svg/icons/puzzle.svg"))
                    .fit_to_exact_size(egui::vec2(15.0, 15.0))
                    .tint(if response.hovered() { TEXT } else { MUTED })
                    .paint_at(ui, icon_rect);
            }
            HomePillIcon::Tools => {
                egui::Image::new(egui::include_image!("../../../../assets/svg/icons/tools.svg"))
                    .fit_to_exact_size(egui::vec2(15.0, 15.0))
                    .tint(if response.hovered() { TEXT } else { MUTED })
                    .paint_at(ui, icon_rect);
            }
        }
        ui.painter().galley(
            egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
            galley,
            TEXT,
        );
        response.clicked()
    }

    pub(super) fn draw_recommended_automations(&mut self, ui: &mut egui::Ui, width: f32) {
        ui.add_space(32.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.label(
                    egui::RichText::new(self.t("RECOMMENDED_AUTOMATIONS$SECTION_LABEL"))
                        .font(theme::semibold(14.0))
                        .color(TEXT),
                );
                ui.add_space(8.0);
                let (rail_rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 140.0), egui::Sense::hover());
                let mut rail = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(egui::Rect::from_min_size(
                            rail_rect.min,
                            egui::vec2(width * 2.0, 140.0),
                        ))
                        .layout(egui::Layout::left_to_right(egui::Align::Min)),
                );
                rail.set_clip_rect(rail_rect.intersect(ui.clip_rect()));
                rail.spacing_mut().item_spacing.x = 12.0;
                for automation in SUGGESTED_AUTOMATIONS {
                    self.automation_card(&mut rail, automation);
                }
            },
        );
    }

    pub(super) fn automation_card(&mut self, ui: &mut egui::Ui, automation: &SuggestedAutomation) {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(220.0, 140.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, 8.0, SURFACE);
        if response.hovered() {
            ui.painter().rect_stroke(
                rect,
                8.0,
                egui::Stroke::new(1.0, BORDER_STRONG),
                egui::StrokeKind::Inside,
            );
        }
        let badge = egui::Rect::from_min_size(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::vec2(40.0, 40.0),
        );
        ui.painter()
            .circle_filled(badge.center(), 20.0, SURFACE_RAISED);
        let glyph = match automation.icon {
            AutomationIcon::Github => {
                egui::Image::new(egui::include_image!("../../../../assets/svg/icons/repo.svg"))
            }
            AutomationIcon::Sparkle => egui::Image::new(egui::include_image!(
                "../../../../assets/svg/icons/sparkle.svg"
            )),
            AutomationIcon::Branch => egui::Image::new(egui::include_image!(
                "../../../../assets/svg/icons/git-branch.svg"
            )),
            AutomationIcon::Slack => {
                egui::Image::new(egui::include_image!("../../../../assets/svg/icons/slack.svg"))
            }
        };
        glyph
            .fit_to_exact_size(egui::vec2(20.0, 20.0))
            .tint(TEXT)
            .paint_at(
                ui,
                egui::Rect::from_center_size(badge.center(), egui::vec2(20.0, 20.0)),
            );
        let plus = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 20.0, rect.top() + 20.0),
            egui::vec2(16.0, 16.0),
        );
        ui.painter()
            .circle_stroke(plus.center(), 8.0, egui::Stroke::new(1.0, BORDER_STRONG));
        theme::plus(ui.painter(), plus, MUTED, 8.0);

        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.top() + 72.0),
            egui::Align2::LEFT_CENTER,
            automation.name,
            theme::semibold(14.0),
            TEXT,
        );
        let desc_galley = ui.painter().layout(
            automation.description.to_string(),
            egui::FontId::proportional(12.0),
            MUTED,
            196.0,
        );
        ui.painter().with_clip_rect(rect.shrink(1.0)).galley(
            egui::pos2(rect.left() + 12.0, rect.top() + 84.0),
            desc_galley,
            MUTED,
        );

        if response.clicked() {
            let on_plus = response
                .interact_pointer_pos()
                .is_some_and(|pos| plus.expand(6.0).contains(pos));
            if on_plus {
                self.automation_dialog = true;
                self.automation_name = automation.name.to_string();
                self.automation_prompt = automation.prompt.to_string();
            } else {
                let working_dir = self.selected_workspace.as_ref().map(|w| w.path.clone());
                self.create_conversation(Some(automation.prompt.to_string()), working_dir);
            }
        }
    }

    pub(super) fn workspace_pill(&mut self, ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
        let font = egui::FontId::proportional(14.0);
        let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
        let width = galley.size().x + 44.0;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            15.0,
            if response.hovered() {
                SURFACE_RAISED
            } else {
                SURFACE
            },
        );
        ui.painter().rect_stroke(
            rect,
            15.0,
            egui::Stroke::new(1.0, BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        theme::folder(
            ui.painter(),
            icon_rect,
            if response.hovered() { TEXT } else { MUTED },
            false,
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
            galley,
            TEXT,
        );
        if selected {
            let x_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 14.0, rect.center().y),
                egui::vec2(18.0, 18.0),
            );
            let x_resp = ui.interact(
                x_rect,
                egui::Id::new(("clear-workspace", label)),
                egui::Sense::click(),
            );
            theme::x(
                ui.painter(),
                x_rect.center(),
                9.0,
                if x_resp.hovered() { TEXT } else { MUTED },
            );
            if x_resp.clicked() {
                self.selected_workspace = None;
                return false;
            }
        }
        response.clicked()
    }

}
