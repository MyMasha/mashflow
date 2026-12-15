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
            egui::vec2(28.0, 28.0),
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

        let target_width = (ui.available_width() - 64.0).clamp(320.0, 720.0);
        let target_left = ui.cursor().left() + (ui.available_width() - target_width) / 2.0;
        let base_top_space = (ui.available_height() * 0.13).max(28.0);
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
        // ── Centered Flowy Logo & Greeting (Design Board 01 · Base / Nouveau projet) ──
        let (hero_rect, _) =
            ui.allocate_exact_size(egui::vec2(width, 96.0), egui::Sense::hover());
        let logo_rect = egui::Rect::from_center_size(
            egui::pos2(hero_rect.center().x, hero_rect.top() + 22.0),
            egui::vec2(36.0, 36.0),
        );
        let mut logo_ui = ui.new_child(egui::UiBuilder::new().max_rect(logo_rect));
        logo_ui.add(
            egui::Image::new(egui::include_image!(
                "../../../../assets/svg/branding/openhands-logo.svg"
            ))
            .fit_to_exact_size(egui::vec2(36.0, 36.0)),
        );
        ui.painter().text(
            egui::pos2(hero_rect.center().x, hero_rect.top() + 72.0),
            egui::Align2::CENTER_CENTER,
            self.tr("What are we working on?", "Sur quoi travaillons-nous ?"),
            theme::semibold(22.0),
            TEXT,
        );
        ui.add_space(16.0);

        let active_ws_label = self
            .selected_workspace
            .as_ref()
            .filter(|w| !crate::model::is_internal_sandbox_workspace(&w.path))
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "MashFlow".to_string());
        let active_ws_path_display = self
            .selected_workspace
            .as_ref()
            .filter(|w| !crate::model::is_internal_sandbox_workspace(&w.path))
            .map(|w| w.path.clone())
            .unwrap_or_else(|| "~/dev/MyMasha/mashflow".to_string());

        self.draw_slash_popup_and_btw(ui, true, width);
        let id = egui::Id::new("composer");
        let focused = ui.memory(|m| m.has_focus(id));
        let focus_t = theme::animate_hover(
            ui.ctx(),
            egui::Id::new("home-composer-focus"),
            focused,
        );
        let card_border_col = theme::lerp_color(BORDER_STRONG, GOLD, focus_t * 0.45);
        let frame = egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, card_border_col))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(18, 16));
        let frame_resp = frame.show(ui, |ui| {
            ui.set_width(width - 36.0);
            self.draw_composer_image_strip(ui, true);
            let enter = if focused && !ui.input(|i| i.modifiers.shift) {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            } else {
                false
            };
            let hint = self.tr(
                "Ask a question or describe a change…",
                "Posez une question ou décrivez une modification…",
            );
            let home_font = egui::FontId::proportional(HOME_INPUT_FONT_SIZE);
            let home_edit = egui::TextEdit::multiline(&mut self.composer)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(hint).color(DIM))
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .font(home_font);
            // UI-CODE-34: Always wrap TextEdit in a constant ScrollArea so crossing max-lines
            // never changes widget hierarchy or drops text focus/cursor position.
            egui::ScrollArea::vertical()
                .id_salt("home-input-scroll")
                .auto_shrink([false, true])
                .max_height(HOME_INPUT_MAX_LINES * HOME_INPUT_LINE_H)
                .show(ui, |ui| {
                    ui.add(home_edit);
                });
            ui.add_space(10.0);
            let can_send = (!self.composer.trim().is_empty() || !self.current_images().is_empty())
                && !self.is_creating;
            let actions = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(actions, 30.0), egui::Sense::hover());

            // ── Right controls first to reserve exact right_reserved_w (UI-CODE-19) ──
            let send_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 15.0, rect.center().y),
                egui::vec2(30.0, 30.0),
            );
            let mic_rect = self.draw_voice_dictation_button(
                ui,
                "home-mic-btn",
                true,
                egui::pos2(send_rect.left() - 22.0, rect.center().y),
            );
            let live_rect = self.draw_live_mode_button(
                ui,
                "home-live-btn",
                mic_rect.left() - 6.0,
                rect.center().y,
            );
            let right_reserved_w = (rect.right() - live_rect.left() + 8.0).max(0.0);
            let left_limit_x = (rect.right() - right_reserved_w).max(rect.left() + 112.0);

            // ── Left controls: `[+]`, `[Model ▾]`, `[Effort : Élevé ▾]`, `[Enhance]` ──
            let add_rect = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 14.0, rect.center().y),
                egui::vec2(28.0, 28.0),
            );
            let add_resp = ui
                .interact(add_rect, egui::Id::new("home-add"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr(
                    "Add files, folder, URL or image (+)",
                    "Ajouter des fichiers, un dossier, une URL ou une image (+)",
                ));
            let plus_active = add_resp.hovered() || self.composer_menu_open.is_some();
            ui.painter().rect_filled(
                add_rect,
                7.0,
                egui::Color32::from_rgb(0x22, 0x22, 0x20),
            );
            ui.painter().rect_stroke(
                add_rect,
                7.0,
                egui::Stroke::new(
                    1.0,
                    if plus_active {
                        GOLD
                    } else {
                        egui::Color32::from_rgb(0x2E, 0x2E, 0x2B)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            theme::plus(ui.painter(), add_rect, TEXT, 12.0);
            if add_resp.clicked() {
                if self.composer_menu_open.is_some() {
                    self.composer_menu_open = None;
                } else {
                    self.composer_menu_open = Some(add_rect.left_top());
                }
            }
            self.draw_composer_plus_menu(ui.ctx(), add_rect);

            let model_left = add_rect.right() + 8.0;
            let avail_after_add = (left_limit_x - model_left).max(76.0);
            let model_max_w = if avail_after_add > 240.0 {
                (avail_after_add - 130.0).clamp(110.0, 220.0)
            } else {
                avail_after_add
            };
            let model_rect = self.draw_model_selector_pill(
                ui,
                "home-model-pill",
                model_left,
                rect.center().y,
                model_max_w,
            );
            let effort_left = model_rect.right() + 8.0;
            let effort_avail = (left_limit_x - effort_left).max(0.0);
            let effort_rect = self.draw_effort_selector_pill(
                ui,
                "home-effort-pill",
                effort_left,
                rect.center().y,
                effort_avail,
            );
            let enhance_left = if effort_rect.width() > 0.0 {
                effort_rect.right() + 8.0
            } else {
                model_rect.right() + 8.0
            };
            let enhance_avail = (left_limit_x - enhance_left).max(0.0);
            let _enhance_rect = self.draw_prompt_enhancer_pill(
                ui,
                "home-enhance-pill",
                true,
                enhance_left,
                rect.center().y,
                enhance_avail,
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
                        egui::CursorIcon::NotAllowed
                    });
                // UI-CODE-35: Paint disabled Send button visibly distinct when `!can_send`.
                if can_send {
                    ui.painter().circle_filled(send_rect.center(), 15.0, GOLD);
                } else {
                    ui.painter().circle_filled(send_rect.center(), 15.0, SURFACE_RAISED);
                    ui.painter().circle_stroke(
                        send_rect.center(),
                        15.0,
                        egui::Stroke::new(1.0, BORDER),
                    );
                }
                let c = send_rect.center();
                let arrow_stroke = egui::Stroke::new(1.9, if can_send { BASE } else { DIM });
                ui.painter().line_segment(
                    [egui::pos2(c.x, c.y + 5.0), egui::pos2(c.x, c.y - 5.0)],
                    arrow_stroke,
                );
                ui.painter().line_segment(
                    [egui::pos2(c.x - 4.2, c.y - 1.0), egui::pos2(c.x, c.y - 5.2)],
                    arrow_stroke,
                );
                ui.painter().line_segment(
                    [egui::pos2(c.x + 4.2, c.y - 1.0), egui::pos2(c.x, c.y - 5.2)],
                    arrow_stroke,
                );
                let send_clicked = send_resp.clicked();
                send_resp.on_hover_text(self.t("CHAT_INTERFACE$TOOLTIP_SEND_MESSAGE"));
                if send_clicked && can_send {
                    let slash_items = self.matching_slash_items(&self.composer);
                    if !slash_items.is_empty() {
                        let idx = self.slash_selected_idx.min(slash_items.len() - 1);
                        let (cmd, _, _, fill_only) = &slash_items[idx];
                        if *fill_only {
                            self.composer = format!("{cmd} ");
                            self.slash_selected_idx = 0;
                        } else {
                            self.try_execute_slash_command(cmd, true);
                        }
                    } else {
                        self.submit();
                    }
                }
            }

            if enter && can_send {
                let slash_items = self.matching_slash_items(&self.composer);
                if !slash_items.is_empty() {
                    let idx = self.slash_selected_idx.min(slash_items.len() - 1);
                    let (cmd, _, _, fill_only) = &slash_items[idx];
                    if *fill_only {
                        self.composer = format!("{cmd} ");
                        self.slash_selected_idx = 0;
                    } else {
                        self.try_execute_slash_command(cmd, true);
                    }
                } else {
                    self.submit();
                }
            }
        });
        self.last_composer_rect = Some(frame_resp.response.rect);

        // ── Project Selector Pill + Branch Pill BELOW Composer Card (image 1 request) ──
        ui.add_space(10.0);
        let (bottom_row_rect, _) =
            ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::hover());

        let font = theme::semibold(12.5);
        let ws_display = truncate_str_to_px(ui.painter(), &active_ws_label, font.clone(), 196.0);
        let galley = ui
            .painter()
            .layout_no_wrap(ws_display, font, TEXT);
        let pill_w = (galley.size().x + 52.0).clamp(142.0, 248.0);
        let ws_hdr_rect = egui::Rect::from_min_size(
            bottom_row_rect.left_top(),
            egui::vec2(pill_w, 30.0),
        );
        let folder_pill_anchor = ws_hdr_rect.left_bottom() + egui::vec2(0.0, 6.0);
        let ws_hdr_resp = ui
            .interact(
                ws_hdr_rect,
                egui::Id::new("home-folder-selector-pill"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}",
                self.tr(
                    "Choose active project folder (This PC or GitHub)",
                    "Choisir le dossier de projet (This PC ou GitHub)",
                ),
                active_ws_path_display
            ));
        let is_menu_open = self.project_menu_open.is_some();
        let ws_hovered = ws_hdr_resp.hovered() || is_menu_open;
        ui.painter().rect_filled(
            ws_hdr_rect,
            8.0,
            if ws_hovered {
                SURFACE_RAISED
            } else {
                egui::Color32::from_rgb(0x18, 0x18, 0x16)
            },
        );
        ui.painter().rect_stroke(
            ws_hdr_rect,
            8.0,
            egui::Stroke::new(1.0, if ws_hovered { GOLD } else { BORDER }),
            egui::StrokeKind::Inside,
        );
        let folder_icon_rect = egui::Rect::from_center_size(
            egui::pos2(ws_hdr_rect.left() + 15.0, ws_hdr_rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        theme::folder(
            ui.painter(),
            folder_icon_rect,
            if ws_hovered { GOLD } else { TEXT_SOFT },
            false,
        );
        ui.painter().galley(
            egui::pos2(
                ws_hdr_rect.left() + 28.0,
                ws_hdr_rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            TEXT,
        );
        ui.painter().text(
            egui::pos2(ws_hdr_rect.right() - 13.0, ws_hdr_rect.center().y),
            egui::Align2::CENTER_CENTER,
            "▾",
            egui::FontId::proportional(11.0),
            if ws_hovered { GOLD } else { MUTED },
        );
        if ws_hdr_resp.clicked() {
            if self.project_menu_open.is_some() {
                self.project_menu_open = None;
                self.project_submenu = None;
            } else {
                self.branch_menu_open = None;
                self.open_project_menu(folder_pill_anchor, None);
            }
        }

        // Branch Selector Pill (`[ git_branch_icon  <branch>  ▾ ]`) next to Folder Pill
        let br_font = egui::FontId::monospace(12.0);
        let raw_branch = if self.active_git_branch.trim().is_empty() {
            "main"
        } else {
            self.active_git_branch.trim()
        };
        let br_display = truncate_str_to_px(ui.painter(), raw_branch, br_font.clone(), 124.0);
        let br_galley = ui
            .painter()
            .layout_no_wrap(br_display, br_font.clone(), TEXT_SOFT);
        let br_w = (br_galley.size().x + 48.0).clamp(88.0, 176.0);
        let br_rect = egui::Rect::from_min_size(
            egui::pos2(ws_hdr_rect.right() + 8.0, bottom_row_rect.top()),
            egui::vec2(br_w, 30.0),
        );
        let br_anchor = br_rect.left_bottom() + egui::vec2(0.0, 6.0);
        let br_resp = ui
            .interact(
                br_rect,
                egui::Id::new("home-branch-selector-pill"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{} : {}",
                self.tr(
                    "Switch or create Git branch",
                    "Changer ou créer une branche Git du projet"
                ),
                raw_branch
            ));
        let is_br_open = self.branch_menu_open.is_some();
        let br_hovered = br_resp.hovered() || is_br_open;
        ui.painter().rect_filled(
            br_rect,
            8.0,
            if br_hovered {
                SURFACE_RAISED
            } else {
                egui::Color32::from_rgb(0x18, 0x18, 0x16)
            },
        );
        ui.painter().rect_stroke(
            br_rect,
            8.0,
            egui::Stroke::new(1.0, if br_hovered { GOLD } else { BORDER }),
            egui::StrokeKind::Inside,
        );
        let br_icon_rect = egui::Rect::from_center_size(
            egui::pos2(br_rect.left() + 14.0, br_rect.center().y),
            egui::vec2(13.0, 13.0),
        );
        theme::git_branch_icon(
            ui.painter(),
            br_icon_rect,
            if br_hovered { GOLD } else { TEXT_SOFT },
        );
        ui.painter().galley(
            egui::pos2(
                br_rect.left() + 26.0,
                br_rect.center().y - br_galley.size().y / 2.0,
            ),
            br_galley,
            if br_hovered { TEXT } else { TEXT_SOFT },
        );
        ui.painter().text(
            egui::pos2(br_rect.right() - 12.0, br_rect.center().y),
            egui::Align2::CENTER_CENTER,
            "▾",
            egui::FontId::proportional(10.0),
            if br_hovered { GOLD } else { MUTED },
        );
        if br_resp.clicked() {
            if self.branch_menu_open.is_some() {
                self.branch_menu_open = None;
            } else {
                self.project_menu_open = None;
                self.project_submenu = None;
                self.refresh_project_branches();
                self.branch_menu_search.clear();
                self.branch_menu_open = Some(br_anchor);
                self.branch_menu_just_opened = true;
            }
        }

        // Subtle path & GitHub status on the right of the bottom row (pixel-clipped so it never overlaps)
        let sync_txt = self.tr("GitHub synced  ", "GitHub synchronisé  ");
        let check_galley = ui
            .painter()
            .layout_no_wrap("✓".to_string(), theme::semibold(11.5), GREEN);
        let sync_galley = ui.painter().layout_no_wrap(
            sync_txt,
            egui::FontId::proportional(11.5),
            MUTED,
        );
        let check_x = bottom_row_rect.right() - 4.0 - check_galley.size().x;
        let sync_left_x = check_x - sync_galley.size().x;
        let avail_path_w = (sync_left_x - (br_rect.right() + 20.0)).max(0.0);
        if avail_path_w > 48.0 {
            let path_font = egui::FontId::monospace(11.0);
            let path_short = truncate_str_to_px(
                ui.painter(),
                &active_ws_path_display,
                path_font.clone(),
                avail_path_w,
            );
            ui.painter().text(
                egui::pos2(br_rect.right() + 12.0, ws_hdr_rect.center().y),
                egui::Align2::LEFT_CENTER,
                path_short,
                path_font,
                DIM,
            );
        }
        ui.painter().galley(
            egui::pos2(check_x, ws_hdr_rect.center().y - check_galley.size().y / 2.0),
            check_galley,
            GREEN,
        );
        ui.painter().galley(
            egui::pos2(sync_left_x, ws_hdr_rect.center().y - sync_galley.size().y / 2.0),
            sync_galley,
            MUTED,
        );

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
