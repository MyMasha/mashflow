use super::*;

impl DesktopApp {
    pub(super) fn draw_conversation(&mut self, ui: &mut egui::Ui) {
        let Some(conversation) = self.current_conversation().cloned() else {
            self.stash_current_draft();
            self.screen = Screen::Home;
            return;
        };
        let conversation_id = conversation.id.clone();
        let conv_ws = conversation.normalized_workspace().unwrap_or_default();
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            self.chat_search_open = !self.chat_search_open;
            if self.chat_search_open {
                self.chat_search_focus_req = true;
            }
        }
        let rect = ui.max_rect();
        let search_bar_h = if self.chat_search_open { 38.0 } else { 0.0 };
        let header_height = 48.0;
        self.sync_composer_images_from_text();
        let has_composer_images = !self.current_images().is_empty();
        let conv_queued_len = self
            .queued_prompts
            .get(&conversation_id)
            .map(|v| v.len())
            .unwrap_or(0);
        let queue_bar_h = if conv_queued_len == 0 {
            0.0
        } else {
            (28.0 + (conv_queued_len.min(3) as f32) * 26.0).min(108.0)
        };
        let base_composer_h = {
            // Grow the composer with the drafted prompt instead of clipping the text:
            // the old fixed 138/204px box made long prompts overflow the window.
            let content_w = (rect.width() - 64.0).min(820.0).max(280.0);
            let composer_w = content_w.min(rect.width() - 32.0);
            let inner_w = (composer_w - 28.0).max(120.0);
            let text_h = wrapped_text_height(
                ui,
                &self.chat_input,
                egui::FontId::proportional(INPUT_FONT_SIZE),
                inner_w,
            )
            .max(INPUT_MIN_LINES * INPUT_LINE_H)
            .min(INPUT_MAX_LINES * INPUT_LINE_H);
            let image_strip_h = if has_composer_images { 66.0 } else { 0.0 };
            COMPOSER_CHROME_H + image_strip_h + text_h
        };
        let composer_height = base_composer_h + queue_bar_h;
        let todo_bar_h = if self.tasks.is_empty() {
            0.0
        } else if self.pending_question.is_some() || self.tasks_collapsed {
            32.0
        } else {
            (34.0 + self.tasks.len() as f32 * 20.0).min(180.0)
        };
        let question_card_h = if let Some(ref q) = self.pending_question {
            let ai_opts = store::normalize_question_options(q.options.clone());
            let content_w = (rect.width() - 64.0).min(820.0).max(280.0);
            let composer_w = content_w.min(rect.width() - 32.0);
            let inner_q_w = (composer_w - 28.0).max(120.0);
            let q_text_h = wrapped_text_height(
                ui,
                &q.question,
                egui::FontId::proportional(12.8),
                inner_q_w,
            )
            .max(18.0);
            let ctx_text_h = if q.context.trim().is_empty() {
                0.0
            } else {
                wrapped_text_height(
                    ui,
                    q.context.trim(),
                    egui::FontId::proportional(11.2),
                    inner_q_w,
                )
                .max(15.0)
                    + 4.0
            };
            let opts_h = (ai_opts.len() as f32) * 32.0;
            // Header (22px) + question + optional context + N AI options (2..=5) + 1 free-form user prompt (3..=6 total)
            (50.0 + q_text_h + ctx_text_h + opts_h + 28.0).clamp(140.0, 320.0)
        } else {
            0.0
        };
        let raw_tasks_h = todo_bar_h + question_card_h;
        let tasks_h = ui.ctx().animate_value_with_time(
            egui::Id::new(("bottom-tasks-or-question-h", &conversation_id)),
            raw_tasks_h,
            0.22,
        );
        // One row per pending folder request, shown just above the composer.
        let folder_banner_h = self.folder_requests.len() as f32 * 52.0;
        let bottom_stack_h = tasks_h + folder_banner_h;
        let header =
            egui::Rect::from_min_size(rect.left_top(), egui::vec2(rect.width(), header_height));
        ui.painter().rect_filled(header, 0.0, BASE);
        ui.painter().hline(
            header.x_range(),
            header.bottom(),
            egui::Stroke::new(1.0, BORDER),
        );

        let back_rect = egui::Rect::from_center_size(
            egui::pos2(header.left() + 22.0, header.center().y),
            egui::vec2(28.0, 28.0),
        );
        let back_resp = ui
            .interact(
                back_rect,
                egui::Id::new("conversation-back"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Back", "Retour"));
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
            if let Some(ref pid) = conversation.parent_id {
                self.show_conversation(pid.clone());
            } else {
                self.navigate_to(Screen::Home);
            }
        }

        draw_status_dot(
            ui.painter(),
            egui::pos2(header.left() + 48.0, header.center().y),
            conversation.status_dot(),
            conversation.sandbox_status.as_deref(),
        );
        let title_right_limit = if conversation.parent_id.is_some() {
            header.right() - 250.0
        } else {
            header.right() - 122.0
        };
        let title_rect = egui::Rect::from_min_max(
            egui::pos2(header.left() + 58.0, header.top() + 8.0),
            egui::pos2(title_right_limit.max(header.left() + 100.0), header.bottom() - 8.0),
        );
        let clean_header_title = crate::model::clean_display_title(&conversation.title);
        self.draw_truncated(ui, title_rect, &clean_header_title, 14.0, TEXT);
        if let Some(ref pid) = conversation.parent_id {
            let parent_pill_rect = egui::Rect::from_center_size(
                egui::pos2(header.right() - 180.0, header.center().y),
                egui::vec2(112.0, 28.0),
            );
            let parent_pill_resp = ui
                .interact(
                    parent_pill_rect,
                    egui::Id::new(("subagent-return-parent", &conversation_id)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Retourner à la conversation principale");
            ui.painter().rect_filled(
                parent_pill_rect,
                6.0,
                if parent_pill_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                parent_pill_rect,
                6.0,
                egui::Stroke::new(1.0, if parent_pill_resp.hovered() { GOLD } else { BORDER_STRONG }),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                parent_pill_rect.center(),
                egui::Align2::CENTER_CENTER,
                self.tr("↩ Parent chat", "↩ Chat principal"),
                egui::FontId::proportional(11.0),
                if parent_pill_resp.hovered() { GOLD } else { TEXT_SOFT },
            );
            if parent_pill_resp.clicked() {
                self.show_conversation(pid.clone());
            }
        }

        // UI-CODE-35: Align top-right action buttons evenly (search -> inspector -> panel toggle)
        // with PointingHand cursor and descriptive tooltips.
        let search_btn_rect = egui::Rect::from_center_size(
            egui::pos2(header.right() - 94.0, header.center().y),
            egui::vec2(28.0, 28.0),
        );
        let search_btn_resp = ui
            .interact(
                search_btn_rect,
                egui::Id::new("conversation-search-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Search in conversation (Ctrl+F)",
                "Rechercher dans la conversation (Ctrl+F)",
            ));
        if search_btn_resp.hovered() || self.chat_search_open {
            ui.painter().rect_filled(search_btn_rect, 6.0, SURFACE_RAISED);
        }
        ui.painter().text(
            search_btn_rect.center(),
            egui::Align2::CENTER_CENTER,
            "🔍",
            egui::FontId::proportional(13.0),
            if self.chat_search_open {
                GOLD
            } else if search_btn_resp.hovered() {
                TEXT
            } else {
                MUTED
            },
        );
        if search_btn_resp.clicked() {
            self.chat_search_open = !self.chat_search_open;
            if self.chat_search_open {
                self.chat_search_focus_req = true;
            }
        }

        // 1. Document / Inspector popover button
        let inspector_active = matches!(self.popup, Some(Popup::Inspector(_)));
        let doc_rect = egui::Rect::from_center_size(
            egui::pos2(header.right() - 58.0, header.center().y),
            egui::vec2(30.0, 28.0),
        );
        let doc_resp = ui
            .interact(
                doc_rect,
                egui::Id::new("conversation-inspector-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Conversation inspector & actions",
                "Inspecteur et actions de la conversation",
            ));
        ui.painter().rect_filled(
            doc_rect,
            7.0,
            if doc_resp.hovered() || inspector_active {
                SURFACE_RAISED
            } else {
                SURFACE
            },
        );
        ui.painter().rect_stroke(
            doc_rect,
            7.0,
            egui::Stroke::new(
                1.0,
                if doc_resp.hovered() || inspector_active {
                    BORDER_STRONG
                } else {
                    BORDER
                },
            ),
            egui::StrokeKind::Inside,
        );
        theme::doc_icon(
            ui.painter(),
            doc_rect.center(),
            15.0,
            if doc_resp.hovered() || inspector_active {
                TEXT
            } else {
                TEXT_SOFT
            },
        );
        if doc_resp.clicked() {
            if inspector_active {
                self.popup = None;
            } else {
                self.popup = Some(Popup::Inspector(egui::pos2(
                    header.right() - 256.0,
                    header.bottom() + 6.0,
                )));
                self.popup_just_opened = true;
            }
        }

        // 3. Right sidebar toggle button (◫)
        let side_rect = egui::Rect::from_center_size(
            egui::pos2(header.right() - 22.0, header.center().y),
            egui::vec2(28.0, 28.0),
        );
        let side_resp = ui
            .interact(
                side_rect,
                egui::Id::new("conversation-right-sidebar-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Toggle Browser & File Explorer panel",
                "Afficher / masquer le panneau Explorateur & Outils",
            ));
        if side_resp.hovered() || self.context_open {
            ui.painter().rect_filled(side_rect, 6.0, SURFACE_RAISED);
        }
        theme::right_sidebar_toggle(
            ui.painter(),
            side_rect,
            if side_resp.hovered() || self.context_open {
                TEXT
            } else {
                MUTED
            },
        );
        if side_resp.clicked() {
            let next = !self.context_open;
            self.set_right_panel_open(next, true);
        }

        // PERF-05: Precompute chat search matches ONLY when `(events_version, query)` changes.
        let search_q_lower = if self.chat_search_open {
            self.chat_search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let search_key = (self.events_version, search_q_lower.clone());
        if self.cached_search_key != search_key {
            self.cached_search_matches.clear();
            if !search_q_lower.is_empty() {
                for ev in &self.events {
                    if ev.text.to_ascii_lowercase().contains(&search_q_lower)
                        || ev.title.to_ascii_lowercase().contains(&search_q_lower)
                        || ev
                            .observation
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&search_q_lower)
                    {
                        self.cached_search_matches.insert(ev.id.clone());
                    }
                }
            }
            self.cached_search_key = search_key;
        }

        if self.chat_search_open {
            let sbar = egui::Rect::from_min_size(
                egui::pos2(rect.left(), header.bottom()),
                egui::vec2(rect.width(), search_bar_h),
            );
            ui.painter().rect_filled(sbar, 0.0, SURFACE);
            ui.painter().hline(
                sbar.x_range(),
                sbar.bottom(),
                egui::Stroke::new(1.0, BORDER),
            );
            let match_count = self.cached_search_matches.len();
            let mut s_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(sbar.shrink2(egui::vec2(18.0, 5.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            s_ui.label(egui::RichText::new("🔍").size(13.0).color(GOLD));
            let search_edit_resp = s_ui.add(
                egui::TextEdit::singleline(&mut self.chat_search_query)
                    .id(egui::Id::new("chat-search-input"))
                    .hint_text("Rechercher dans la conversation (Ctrl+F)...")
                    .desired_width(280.0),
            );
            if self.chat_search_focus_req {
                search_edit_resp.request_focus();
                self.chat_search_focus_req = false;
            }
            s_ui.label(
                egui::RichText::new(format!("{match_count} résultat(s)"))
                    .size(11.5)
                    .color(if match_count > 0 { GOLD } else { MUTED }),
            );
            if s_ui
                .selectable_label(
                    self.chat_search_filter_only,
                    egui::RichText::new("Filtrer uniquement").size(11.5),
                )
                .clicked()
            {
                self.chat_search_filter_only = !self.chat_search_filter_only;
            }
            if s_ui
                .add(egui::Button::new("✕").min_size(egui::vec2(28.0, 28.0)))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.chat_search_open = false;
                self.chat_search_query.clear();
            }
        }

        let chat_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left(), header.bottom() + search_bar_h),
            egui::pos2(
                rect.right(),
                (rect.bottom() - composer_height - bottom_stack_h).max(header.bottom() + search_bar_h),
            ),
        );
        let content_width = (chat_rect.width() - 64.0).min(820.0).max(280.0);
        if (content_width - self.event_heights_width).abs() > 2.0 {
            self.event_heights.clear();
            self.event_heights_width = content_width;
        }
        let mut chat_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(chat_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let scroll_output = egui::ScrollArea::vertical()
            .id_salt(("chat-scroll", conversation_id.clone()))
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(&mut chat_ui, |ui| {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    let padding = ((ui.available_width() - content_width) / 2.0).max(0.0);
                    ui.add_space(padding);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                        if self.events_offset > 0 {
                            ui.add_space(4.0);
                            if ui
                                .add_sized(
                                    [content_width, 26.0],
                                    egui::Button::new(
                                        egui::RichText::new(self.tr(
                                            "Load earlier messages",
                                            "Charger les messages precedents",
                                        ))
                                        .size(11.5),
                                    )
                                    .fill(SURFACE),
                                )
                                .clicked()
                            {
                                self.scroll_anchor = self.events.first().map(|event| event.id.clone());
                                self.scroll_anchor_active = true;
                                self.load_older_request = true;
                            }
                            ui.add_space(6.0);
                        }
                        if self.events.is_empty() {
                            if let Some(error) = &self.events_error {
                                ui.label(egui::RichText::new(error).size(13.0).color(RED));
                            } else {
                                ui.label(
                                    egui::RichText::new(self.tr(
                                        "Send a message to start the conversation.",
                                        "Envoyez un message pour démarrer la conversation.",
                                    ))
                                    .size(13.0)
                                    .color(MUTED),
                                );
                            }
                        }
                        let search_active = !search_q_lower.is_empty();
                        let clip = ui.clip_rect();
                        let cull_top = clip.top() - 400.0;
                        let cull_bottom = clip.bottom() + 400.0;
                        let mut events = std::mem::take(&mut self.events);
                        let last_reasoning_idx =
                            events.iter().rposition(|ev| ev.kind == ChatKind::Reasoning);
                        let mut index = 0;
                        while index < events.len() {
                            let event_top = ui.cursor().top();
                            let matches_search =
                                search_active && self.cached_search_matches.contains(&events[index].id);
                            if search_active && !matches_search && self.chat_search_filter_only {
                                index += 1;
                                continue;
                            }
                            // PERF-05: Viewport culling using cached rendered heights (`event_heights`).
                            // Items outside `[clip.top() - 400.0, clip.bottom() + 400.0]` with known height
                            // reserve exact vertical space without invoking CommonMarkViewer.
                            let is_scroll_anchor = self.scroll_anchor_active
                                && self.scroll_anchor.as_deref() == Some(events[index].id.as_str());
                            if !is_scroll_anchor {
                                if let Some(&known_h) = self.event_heights.get(&events[index].id) {
                                    if event_top + known_h < cull_top || event_top > cull_bottom {
                                        ui.add_space(known_h);
                                        if events[index].kind == ChatKind::Action
                                            && events[index].observation.is_none()
                                            && events
                                                .get(index + 1)
                                                .is_some_and(|n| n.kind == ChatKind::Observation)
                                        {
                                            index += 1;
                                        }
                                        index += 1;
                                        continue;
                                    }
                                }
                            }
                            if matches_search {
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new("🔍 Correspondance trouvée")
                                        .size(10.5)
                                        .color(GOLD),
                                );
                            }
                            // Move the event out of the list instead of deep-cloning it: a long
                            // conversation used to clone every message (tool outputs included)
                            // on every single repaint, which made big chats feel frozen.
                            let slot = index;
                            let event = std::mem::replace(&mut events[slot], ChatEvent::default());
                            let ev_slide_y = if let Some(spawned) = self.event_spawn_times.get(&event.id) {
                                let raw_t = (spawned.elapsed().as_secs_f32() / 0.26).clamp(0.0, 1.0);
                                if raw_t < 1.0 {
                                    ui.ctx().request_repaint();
                                }
                                (1.0 - theme::ease_out_cubic(raw_t)) * 14.0
                            } else {
                                0.0
                            };
                            if ev_slide_y > 0.1 {
                                ui.add_space(ev_slide_y);
                            }
                            match event.kind {
                                ChatKind::User => {
                                    ui.add_space(14.0);
                                    let mut bubble_rect = egui::Rect::NOTHING;
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                        if ev_slide_y > 0.1 {
                                            ui.add_space(ev_slide_y * 0.6);
                                        }
                                        let inner = egui::Frame::NONE
                                            .fill(SURFACE_RAISED)
                                            .corner_radius(16.0)
                                            .inner_margin(egui::Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.set_max_width((content_width * 0.72).min(620.0));
                                                ui.vertical(|ui| {
                                                let mut images: Vec<String> = Vec::new();
                                                let mut rest = String::new();
                                                for line in event.text.lines() {
                                                    let trimmed_line = line.trim();
                                                    if let Some(path) = trimmed_line
                                                        .strip_prefix("[Image: ")
                                                        .and_then(|value| value.strip_suffix(']'))
                                                    {
                                                        images.push(path.trim().to_string());
                                                        continue;
                                                    }
                                                    rest.push_str(line);
                                                    rest.push('\n');
                                                }
                                                let mut clicked_copy_img: Option<String> = None;
                                                for path in &images {
                                                    match self.texture_for(ui.ctx(), path) {
                                                        Some(texture) => {
                                                            let is_sel = self.selected_image_path.as_deref() == Some(path.as_str());
                                                            let img_resp = ui
                                                                .add(
                                                                    egui::Image::new(&texture)
                                                                        .max_width(240.0)
                                                                        .corner_radius(8.0)
                                                                        .sense(egui::Sense::click()),
                                                                )
                                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                                .on_hover_text(self.tr(
                                                                    "Click or press Ctrl+C to copy image",
                                                                    "Cliquer ou Ctrl+C pour copier l'image",
                                                                ));
                                                            if img_resp.hovered() {
                                                                self.hovered_image_path = Some(path.clone());
                                                            }
                                                            if img_resp.hovered() || is_sel {
                                                                ui.painter().rect_stroke(
                                                                    img_resp.rect,
                                                                    8.0,
                                                                    egui::Stroke::new(1.5, GOLD),
                                                                    egui::StrokeKind::Inside,
                                                                );
                                                                let badge = egui::Rect::from_min_size(
                                                                    egui::pos2(
                                                                        img_resp.rect.right() - 68.0,
                                                                        img_resp.rect.top() + 6.0,
                                                                    ),
                                                                    egui::vec2(62.0, 20.0),
                                                                );
                                                                ui.painter().rect_filled(
                                                                    badge,
                                                                    5.0,
                                                                    egui::Color32::from_rgba_unmultiplied(0x14, 0x14, 0x14, 220),
                                                                );
                                                                ui.painter().text(
                                                                    badge.center(),
                                                                    egui::Align2::CENTER_CENTER,
                                                                    "📋 Ctrl+C",
                                                                    egui::FontId::proportional(10.5),
                                                                    GOLD,
                                                                );
                                                            }
                                                            if img_resp.clicked() || img_resp.secondary_clicked() {
                                                                clicked_copy_img = Some(path.clone());
                                                            }
                                                            ui.add_space(4.0);
                                                        }
                                                        None => {
                                                            ui.label(
                                                                egui::RichText::new(format!(
                                                                    "[image unavailable] {path}"
                                                                ))
                                                                .size(11.5)
                                                                .color(MUTED),
                                                            );
                                                        }
                                                    }
                                                }
                                                if let Some(cp) = clicked_copy_img {
                                                    self.copy_image_to_clipboard(&cp);
                                                }
                                                if !images.is_empty() && !rest.trim().is_empty() {
                                                    ui.add_space(2.0);
                                                    let sep_y = ui.cursor().top();
                                                    let r = ui.max_rect();
                                                    ui.painter().hline(
                                                        r.x_range(),
                                                        sep_y,
                                                        egui::Stroke::new(1.0, BORDER),
                                                    );
                                                    ui.add_space(6.0);
                                                }
                                                if !rest.trim().is_empty() {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(rest.trim())
                                                                .size(14.5)
                                                                .color(TEXT),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                                });
                                            });
                                        bubble_rect = inner.response.rect;
                                    });
                                    if bubble_rect.is_finite() {
                                        // UI-CODE-20: 28x28 hitboxes and union hover rect eliminate the 4px dead gap.
                                        let icons_w = 3.0 * 28.0 + 2.0 * 4.0;
                                        let icons_rect = egui::Rect::from_min_size(
                                            egui::pos2(bubble_rect.right() - icons_w, bubble_rect.bottom() + 4.0),
                                            egui::vec2(icons_w, 28.0),
                                        );
                                        let hover_zone = bubble_rect.union(icons_rect);
                                        let hovered = ui.rect_contains_pointer(hover_zone);
                                        if hovered {
                                            let actions = [
                                                ("rewind", 0usize),
                                                ("copy", 1),
                                                ("fork", 2),
                                            ];
                                            for (name, index) in actions {
                                                let rect = egui::Rect::from_min_size(
                                                    egui::pos2(
                                                        icons_rect.left() + index as f32 * 32.0,
                                                        icons_rect.top(),
                                                    ),
                                                    egui::vec2(28.0, 28.0),
                                                );
                                                let response = ui.interact(
                                                    rect,
                                                    egui::Id::new((name, event.id.clone())),
                                                    egui::Sense::click(),
                                                );
                                                let response =
                                                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                                if response.hovered() {
                                                    ui.painter().rect_filled(rect, 5.0, SURFACE_RAISED);
                                                }
                                                let color = if response.hovered() { TEXT } else { MUTED };
                                                match name {
                                                    "rewind" => theme::rewind(
                                                        ui.painter(),
                                                        rect.center(),
                                                        13.0,
                                                        color,
                                                    ),
                                                    "copy" => theme::copy_icon(
                                                        ui.painter(),
                                                        rect.center(),
                                                        13.0,
                                                        color,
                                                    ),
                                                    _ => theme::fork_icon(
                                                        ui.painter(),
                                                        rect.center(),
                                                        13.0,
                                                        color,
                                                    ),
                                                }
                                                if response.clicked() {
                                                    match name {
                                                        "rewind" => {
                                                            self.confirm = Some(ConfirmKind::Rewind {
                                                                id: conversation_id.clone(),
                                                                event_id: event.id.clone(),
                                                            });
                                                        }
                                                        "copy" => {
                                                            let first_img = event.text.lines().find_map(|l| {
                                                                l.strip_prefix("[Image: ")
                                                                    .and_then(|v| v.strip_suffix(']'))
                                                                    .map(str::to_string)
                                                            });
                                                            if let Some(img_path) = first_img {
                                                                self.copy_image_to_clipboard(&img_path);
                                                            } else {
                                                                ui.ctx().copy_text(event.text.clone());
                                                                self.toast(
                                                                    self.tr("Copied.", "Copié."),
                                                                    false,
                                                                );
                                                            }
                                                        }
                                                        _ => {
                                                            self.spawn_fork_conversation(
                                                                conversation_id.clone(),
                                                                event.id.clone(),
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    ui.add_space(28.0);
                                }
                                ChatKind::Assistant => {
                                    ui.add_space(18.0);
                                    ui.label(
                                        egui::RichText::new(self.tr("Assistant", "Assistant"))
                                            .size(11.0)
                                            .color(MUTED),
                                    );
                                    ui.add_space(4.0);
                                    ui.scope(|ui| {
                                        ui.style_mut().text_styles.insert(
                                            egui::TextStyle::Body,
                                            egui::FontId::proportional(14.5),
                                        );
                                        let has_table = event
                                            .text
                                            .lines()
                                            .any(|line| line.trim_start().starts_with('|'));
                                        if has_table {
                                            egui::ScrollArea::horizontal()
                                                .id_salt(("markdown-table", event.id.clone()))
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    CommonMarkViewer::new().show(
                                                        ui,
                                                        &mut self.markdown_cache,
                                                        &event.text,
                                                    );
                                                });
                                        } else {
                                            CommonMarkViewer::new().show(
                                                ui,
                                                &mut self.markdown_cache,
                                                &event.text,
                                            );
                                        }
                                    });
                                    ui.add_space(6.0);
                                }
                                ChatKind::Reasoning => {
                                    let _ = last_reasoning_idx;
                                    // Persisted reasoning blocks have finished thinking, so they
                                    // auto-collapse by default and expand on user click.
                                    let expanded = self.expanded_events.contains(&event.id);
                                    let preview_line = event
                                        .text
                                        .lines()
                                        .map(str::trim)
                                        .find(|l| !l.is_empty())
                                        .unwrap_or("")
                                        .to_string();
                                    ui.add_space(10.0);
                                    egui::Frame::NONE
                                        .fill(SURFACE)
                                        .stroke(egui::Stroke::new(1.0, BORDER))
                                        .corner_radius(10.0)
                                        .show(ui, |ui| {
                                            ui.set_width(content_width);
                                            let (header, response) = ui.allocate_exact_size(
                                                egui::vec2(ui.available_width(), 32.0),
                                                egui::Sense::click(),
                                            );
                                            let response = response
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            let r_hover_t = theme::animate_hover(
                                                ui.ctx(),
                                                egui::Id::new(("reasoning-hdr-hover", &event.id)),
                                                response.hovered(),
                                            );
                                            if r_hover_t > 0.01 {
                                                ui.painter().rect_filled(
                                                    header,
                                                    10.0,
                                                    SURFACE_RAISED.gamma_multiply(r_hover_t),
                                                );
                                            }
                                            theme::chevron(
                                                ui.painter(),
                                                egui::pos2(
                                                    header.left() + 12.0 + r_hover_t * 1.0,
                                                    header.center().y,
                                                ),
                                                7.5,
                                                theme::lerp_color(MUTED, TEXT, r_hover_t),
                                                if expanded {
                                                    theme::Chevron::Down
                                                } else {
                                                    theme::Chevron::Right
                                                },
                                            );
                                            let toggle_label = if expanded {
                                                self.tr("Collapse \u{2212}", "Replier \u{2212}")
                                            } else {
                                                self.tr("Expand +", "Déplier +")
                                            };
                                            let btn_galley = ui.painter().layout_no_wrap(
                                                toggle_label,
                                                egui::FontId::proportional(11.5),
                                                if response.hovered() { TEXT } else { MUTED },
                                            );
                                            let pill_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    header.right() - btn_galley.size().x - 26.0,
                                                    header.center().y - 11.0,
                                                ),
                                                egui::vec2(btn_galley.size().x + 16.0, 22.0),
                                            );
                                            let title_text = if expanded || preview_line.is_empty()
                                            {
                                                self.tr("🧠 Reasoning", "🧠 Réflexion")
                                            } else {
                                                format!(
                                                    "{} · {}",
                                                    self.tr("🧠 Reasoning", "🧠 Réflexion"),
                                                    preview_line
                                                )
                                            };
                                            let label_left = header.left() + 24.0;
                                            let label_right =
                                                (pill_rect.left() - 8.0).max(label_left + 16.0);
                                            let label_galley = truncate_text_to_px(
                                                ui.painter(),
                                                &title_text,
                                                egui::FontId::proportional(12.0),
                                                theme::lerp_color(MUTED, TEXT_SOFT, r_hover_t),
                                                label_right - label_left,
                                            );
                                            let label_clip = egui::Rect::from_min_max(
                                                egui::pos2(label_left, header.top()),
                                                egui::pos2(label_right, header.bottom()),
                                            );
                                            ui.painter().with_clip_rect(label_clip).galley(
                                                egui::pos2(
                                                    label_left,
                                                    header.center().y
                                                        - label_galley.size().y * 0.5,
                                                ),
                                                label_galley,
                                                theme::lerp_color(MUTED, TEXT_SOFT, r_hover_t),
                                            );
                                            ui.painter().rect_filled(pill_rect, 5.0, BASE);
                                            ui.painter().galley(
                                                egui::pos2(
                                                    pill_rect.left() + 8.0,
                                                    pill_rect.center().y
                                                        - btn_galley.size().y / 2.0,
                                                ),
                                                btn_galley,
                                                if response.hovered() { TEXT } else { MUTED },
                                            );
                                            if response.clicked() {
                                                if expanded {
                                                    self.expanded_events.remove(&event.id);
                                                    self.collapsed_reasoning
                                                        .insert(event.id.clone());
                                                } else {
                                                    self.collapsed_reasoning.remove(&event.id);
                                                    self.expanded_events
                                                        .insert(event.id.clone());
                                                }
                                            }
                                            if expanded {
                                                egui::Frame::NONE
                                                    .fill(egui::Color32::from_rgb(0x13, 0x13, 0x16))
                                                    .inner_margin(egui::Margin::symmetric(14, 10))
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        egui::ScrollArea::vertical()
                                                            .id_salt((
                                                                "reasoning-scroll",
                                                                &event.id,
                                                            ))
                                                            .max_height(320.0)
                                                            .auto_shrink([false, true])
                                                            .show(ui, |ui| {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(
                                                                            &event.text,
                                                                        )
                                                                        .size(12.5)
                                                                        .italics()
                                                                        .color(TEXT_SOFT),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            });
                                                    });
                                            }
                                        });
                                    ui.add_space(4.0);
                                }
                                ChatKind::Action | ChatKind::Observation => {
                                    let mut obs_text = event.observation.clone();
                                    let mut obs_err = event.is_error;
                                    if obs_text.is_none() {
                                        if let Some(next) = events.get(index + 1) {
                                            if next.kind == ChatKind::Observation {
                                                obs_text = Some(next.text.clone());
                                                obs_err = next.is_error;
                                                index += 1;
                                            }
                                        }
                                    }
                                    let mut raw_tool_label = event.title.replace(" • ", " · ");
                                    if raw_tool_label == "multi_edit · MultiEditAction" {
                                        if let Some(obs_s) = obs_text.as_deref() {
                                            if let Some(after) =
                                                obs_s.strip_prefix("multi_edit applied atomically: ")
                                            {
                                                let path_part = after
                                                    .split(" (")
                                                    .next()
                                                    .unwrap_or("")
                                                    .trim();
                                                if !path_part.is_empty() {
                                                    raw_tool_label =
                                                        format!("multi_edit · {path_part}");
                                                }
                                            }
                                        }
                                    }
                                    let is_code_edit_tool = raw_tool_label.starts_with("write_file ·")
                                        || raw_tool_label.starts_with("edit_file ·")
                                        || raw_tool_label.starts_with("multi_edit ·")
                                        || raw_tool_label.starts_with("apply_patch ·")
                                        || raw_tool_label.starts_with("write ·")
                                        || raw_tool_label.starts_with("edit ·");
                                    let obs_str_check = obs_text.as_deref().unwrap_or("");
                                    let director_bad = obs_err
                                        || obs_str_check.contains("🛑")
                                        || obs_str_check.contains("[auto-check: ✗")
                                        || obs_str_check.contains("[auto-check: ⚠️");
                                    if is_code_edit_tool && obs_text.is_some() {
                                        if director_bad {
                                            raw_tool_label.push_str("  ·  🛑 Directeur IA : ⚠️");
                                        } else {
                                            raw_tool_label.push_str("  ·  🛡️ Directeur IA : ✓ OK");
                                        }
                                    }
                                    let expanded = self.expanded_events.contains(&event.id);
                                    let has_obs = obs_text.is_some();
                                    ui.add_space(10.0);
                                    egui::Frame::NONE
                                        .fill(SURFACE)
                                        .stroke(egui::Stroke::new(1.0, BORDER))
                                        .corner_radius(10.0)
                                        .show(ui, |ui| {
                                            ui.set_width(content_width);
                                            let (header, response) = ui.allocate_exact_size(
                                                egui::vec2(ui.available_width(), 34.0),
                                                egui::Sense::click(),
                                            );
                                            let response =
                                                response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                            let act_hover_t = theme::animate_hover(
                                                ui.ctx(),
                                                egui::Id::new(("action-hdr-hover", &event.id)),
                                                response.hovered(),
                                            );
                                            if act_hover_t > 0.01 {
                                                ui.painter().rect_filled(
                                                    header,
                                                    10.0,
                                                    SURFACE_RAISED.gamma_multiply(act_hover_t),
                                                );
                                            }
                                            let dot_color = if !has_obs {
                                                GOLD
                                            } else if obs_err || director_bad {
                                                RED
                                            } else {
                                                GREEN
                                            };
                                            ui.painter().circle_filled(
                                                egui::pos2(header.left() + 14.0, header.center().y),
                                                3.5,
                                                dot_color,
                                            );
                                            let toggle_label = if expanded {
                                                self.tr("Collapse \u{2212}", "Replier \u{2212}")
                                            } else {
                                                self.tr("Expand +", "Déplier +")
                                            };
                                            let btn_galley = ui.painter().layout_no_wrap(
                                                toggle_label,
                                                egui::FontId::proportional(11.5),
                                                if response.hovered() { TEXT } else { MUTED },
                                            );
                                            let pill_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    header.right() - btn_galley.size().x - 26.0,
                                                    header.center().y - 11.0,
                                                ),
                                                egui::vec2(btn_galley.size().x + 16.0, 22.0),
                                            );
                                            let label_left = header.left() + 26.0;
                                            let label_right =
                                                (pill_rect.left() - 8.0).max(label_left + 16.0);
                                            let label_galley = truncate_text_to_px(
                                                ui.painter(),
                                                &raw_tool_label,
                                                egui::FontId::monospace(11.5),
                                                TEXT_SOFT,
                                                label_right - label_left,
                                            );
                                            let label_clip = egui::Rect::from_min_max(
                                                egui::pos2(label_left, header.top()),
                                                egui::pos2(label_right, header.bottom()),
                                            );
                                            ui.painter().with_clip_rect(label_clip).galley(
                                                egui::pos2(
                                                    label_left,
                                                    header.center().y
                                                        - label_galley.size().y * 0.5,
                                                ),
                                                label_galley,
                                                TEXT_SOFT,
                                            );
                                            ui.painter().rect_filled(pill_rect, 5.0, BASE);
                                            ui.painter().galley(
                                                egui::pos2(
                                                    pill_rect.left() + 8.0,
                                                    pill_rect.center().y - btn_galley.size().y / 2.0,
                                                ),
                                                btn_galley,
                                                if response.hovered() { TEXT } else { MUTED },
                                            );
                                            if response.clicked() {
                                                if expanded {
                                                    self.expanded_events.remove(&event.id);
                                                } else {
                                                    self.expanded_events.insert(event.id.clone());
                                                }
                                            }
                                            if expanded {
                                                let cmd_input = event.text.trim();
                                                let out_str = obs_text
                                                    .as_deref()
                                                    .map(str::trim)
                                                    .unwrap_or("");
                                                let tool_images: Vec<String> = out_str
                                                    .lines()
                                                    .filter_map(|l| {
                                                        l.trim()
                                                            .strip_prefix("[Image: ")
                                                            .and_then(|s| s.strip_suffix(']'))
                                                            .map(|s| s.trim().to_string())
                                                    })
                                                    .collect();
                                                let combined = if !cmd_input.is_empty() && !out_str.is_empty() && cmd_input != out_str {
                                                    format!("$ {cmd_input}\n\n{out_str}")
                                                } else if !out_str.is_empty() {
                                                    out_str.to_string()
                                                } else {
                                                    cmd_input.to_string()
                                                };
                                                egui::Frame::NONE
                                                    .fill(egui::Color32::from_rgb(0x11, 0x11, 0x11))
                                                    .inner_margin(egui::Margin::symmetric(14, 10))
                                                    .show(ui, |ui| {
                                                        ui.set_width(ui.available_width());
                                                        for img_path in &tool_images {
                                                            if let Some(tex) = self.texture_for(ui.ctx(), img_path) {
                                                                let max_w = ui.available_width().min(480.0);
                                                                let sz = tex.size_vec2();
                                                                let scale = (max_w / sz.x.max(1.0)).min(260.0 / sz.y.max(1.0)).min(1.0);
                                                                let disp = sz * scale;
                                                                let (r, resp) = ui.allocate_exact_size(disp, egui::Sense::click());
                                                                ui.painter().image(
                                                                    tex.id(),
                                                                    r,
                                                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                                    egui::Color32::WHITE,
                                                                );
                                                                if resp.hovered() {
                                                                    self.hovered_image_path = Some(img_path.clone());
                                                                    ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(1.5, GOLD), egui::StrokeKind::Inside);
                                                                }
                                                                if resp.clicked() {
                                                                    self.set_right_panel_open(true, true);
                                                                    self.right_panel_tab = RightPanelTab::Browser;
                                                                }
                                                                ui.add_space(6.0);
                                                            }
                                                        }
                                                        egui::ScrollArea::vertical()
                                                            .id_salt(("tool-scroll", &event.id))
                                                            .max_height(280.0)
                                                            .auto_shrink([false, true])
                                                            .show(ui, |ui| {
                                                                 ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(combined)
                                                                            .font(egui::FontId::monospace(12.0))
                                                                            .color(TEXT_SOFT),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            });
                                                        if (is_code_edit_tool || out_str.contains("Directeur IA")) && has_obs {
                                                            ui.add_space(6.0);
                                                            let (verdict_bg, verdict_border, verdict_color, verdict_text) = if director_bad {
                                                                (
                                                                    egui::Color32::from_rgba_unmultiplied(0x3B, 0x14, 0x18, 220),
                                                                    RED,
                                                                    RED,
                                                                    self.tr(
                                                                        "🛑 Director AI & Auto-Review: Issue detected — agent notified to fix it",
                                                                        "🛑 Directeur IA & Auto-Review : Anomalie détectée — correction demandée à l'agent",
                                                                    ),
                                                                )
                                                            } else {
                                                                (
                                                                    egui::Color32::from_rgba_unmultiplied(0x11, 0x2B, 0x1E, 220),
                                                                    GREEN,
                                                                    GREEN,
                                                                    self.tr(
                                                                        "🛡️ Director AI & Auto-Review: ✓ Everything is good (syntax, delimiters & SAST security OK)",
                                                                        "🛡️ Directeur IA & Auto-Review : ✓ Tout est bon (syntaxe, délimiteurs & sécurité SAST validés)",
                                                                    ),
                                                                )
                                                            };
                                                            egui::Frame::NONE
                                                                .fill(verdict_bg)
                                                                .stroke(egui::Stroke::new(1.0, verdict_border.gamma_multiply(0.65)))
                                                                .corner_radius(6.0)
                                                                .inner_margin(egui::Margin::symmetric(10, 6))
                                                                .show(ui, |ui| {
                                                                    ui.set_width(ui.available_width());
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(verdict_text)
                                                                                .size(11.5)
                                                                                .strong()
                                                                                .color(verdict_color),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                });
                                                        }
                                                        ui.add_space(6.0);
                                                        ui.horizontal(|ui| {
                                                            if ui
                                                                .small_button(self.tr("▲ Collapse", "▲ Replier"))
                                                                .clicked()
                                                            {
                                                                self.expanded_events.remove(&event.id);
                                                            }
                                                            if ui
                                                                .small_button(self.tr("Copy output", "Copier la sortie"))
                                                                .clicked()
                                                            {
                                                                let to_copy = obs_text
                                                                    .clone()
                                                                    .unwrap_or_else(|| event.text.clone());
                                                                ui.ctx().copy_text(to_copy);
                                                            }
                                                            let norm_t = raw_tool_label
                                                                .split("  ·  ")
                                                                .next()
                                                                .unwrap_or(&raw_tool_label)
                                                                .trim();
                                                            let file_target = norm_t
                                                                .strip_prefix("write_file · ")
                                                                .or_else(|| norm_t.strip_prefix("edit_file · "))
                                                                .or_else(|| norm_t.strip_prefix("multi_edit · "))
                                                                .or_else(|| norm_t.strip_prefix("apply_patch · "))
                                                                .or_else(|| norm_t.strip_prefix("write · "))
                                                                .or_else(|| norm_t.strip_prefix("edit · "))
                                                                .map(|s| s.split(',').next().unwrap_or(s).trim())
                                                                .filter(|s| !s.is_empty() && *s != "MultiEditAction" && *s != "ApplyPatchAction");
                                                            if let Some(ft) = file_target {
                                                                if ui
                                                                    .small_button(
                                                                        egui::RichText::new("↩ Annuler ce fichier")
                                                                            .color(RED),
                                                                    )
                                                                    .on_hover_text("Restaurer le fichier avant cette modification (Checkpoint)")
                                                                    .clicked()
                                                                {
                                                                    self.confirm = Some(ConfirmKind::RevertFile {
                                                                        conv_id: conversation_id.clone(),
                                                                        workspace: conv_ws.clone(),
                                                                        file_path: ft.to_string(),
                                                                        action_id: Some(event.id.clone()),
                                                                    });
                                                                }
                                                            }
                                                        });
                                                    });
                                            }
                                        });
                                    ui.add_space(4.0);
                                }
                                ChatKind::Error => {
                                    ui.add_space(10.0);
                                    egui::Frame::NONE
                                        .fill(egui::Color32::from_rgb(0x2A, 0x16, 0x16))
                                        .stroke(egui::Stroke::new(1.0, RED))
                                        .corner_radius(10.0)
                                        .inner_margin(egui::Margin::symmetric(14, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(content_width);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&event.text).size(13.5).color(TEXT),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    ui.add_space(4.0);
                                }
                            }
                            let rendered_h = (ui.cursor().top() - event_top).max(1.0);
                            self.event_heights.insert(event.id.clone(), rendered_h);
                            if self.scroll_anchor_active {
                                if self.scroll_anchor.as_deref() == Some(event.id.as_str()) {
                                    let rect = egui::Rect::from_min_size(
                                        egui::pos2(ui.max_rect().left(), event_top),
                                        egui::vec2(ui.available_width().max(1.0), 1.0),
                                    );
                                    ui.scroll_to_rect(rect, Some(egui::Align::TOP));
                                    self.scroll_anchor_active = false;
                                    self.scroll_anchor = None;
                                }
                            }
                            // Put the event back in place (see the `mem::replace` above).
                            events[slot] = event;
                            index += 1;
                        }
                        if self.events_for.as_deref() == Some(conversation_id.as_str()) {
                            if self.events.is_empty() {
                                self.events = events;
                            } else {
                                for new_ev in std::mem::take(&mut self.events) {
                                    if !events.iter().any(|e| e.id == new_ev.id) {
                                        events.push(new_ev);
                                    }
                                }
                                crate::model::pair_action_observations(&mut events);
                                self.events = events;
                            }
                        }
                        if !self.stream_reasoning.trim().is_empty() {
                            let actively_reasoning = self.stream_text.trim().is_empty();
                            let expanded = self.live_reasoning_expanded;
                            let preview_line = self
                                .stream_reasoning
                                .lines()
                                .rev()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("")
                                .to_string();
                            ui.add_space(10.0);
                            egui::Frame::NONE
                                .fill(SURFACE)
                                .stroke(egui::Stroke::new(
                                    1.0,
                                    if actively_reasoning { BORDER_STRONG } else { BORDER },
                                ))
                                .corner_radius(10.0)
                                .show(ui, |ui| {
                                    ui.set_width(content_width);
                                    let (header, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 32.0),
                                        egui::Sense::click(),
                                    );
                                    let response =
                                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let r_hover_t = theme::animate_hover(
                                        ui.ctx(),
                                        egui::Id::new("live-reasoning-hdr-hover"),
                                        response.hovered(),
                                    );
                                    if r_hover_t > 0.01 {
                                        ui.painter().rect_filled(
                                            header,
                                            10.0,
                                            SURFACE_RAISED.gamma_multiply(r_hover_t),
                                        );
                                    }
                                    theme::chevron(
                                        ui.painter(),
                                        egui::pos2(
                                            header.left() + 12.0 + r_hover_t * 1.0,
                                            header.center().y,
                                        ),
                                        7.5,
                                        if actively_reasoning {
                                            GOLD
                                        } else {
                                            theme::lerp_color(MUTED, TEXT, r_hover_t)
                                        },
                                        if expanded {
                                            theme::Chevron::Down
                                        } else {
                                            theme::Chevron::Right
                                        },
                                    );
                                    let toggle_label = if expanded {
                                        self.tr("Collapse \u{2212}", "Replier \u{2212}")
                                    } else {
                                        self.tr("Expand +", "Déplier +")
                                    };
                                    let btn_galley = ui.painter().layout_no_wrap(
                                        toggle_label,
                                        egui::FontId::proportional(11.5),
                                        if response.hovered() { TEXT } else { MUTED },
                                    );
                                    let pill_rect = egui::Rect::from_min_size(
                                        egui::pos2(
                                            header.right() - btn_galley.size().x - 26.0,
                                            header.center().y - 11.0,
                                        ),
                                        egui::vec2(btn_galley.size().x + 16.0, 22.0),
                                    );
                                    let title_text = if actively_reasoning {
                                        if expanded || preview_line.is_empty() {
                                            format!(
                                                "{} ({})",
                                                self.tr(
                                                    "🧠 Reasoning in progress…",
                                                    "🧠 Réflexion en cours…"
                                                ),
                                                crate::llm::normalize_reasoning_effort(
                                                    &self.prefs.reasoning_effort
                                                )
                                            )
                                        } else {
                                            format!(
                                                "{} · {}",
                                                self.tr(
                                                    "🧠 Reasoning in progress…",
                                                    "🧠 Réflexion en cours…"
                                                ),
                                                preview_line
                                            )
                                        }
                                    } else if expanded || preview_line.is_empty() {
                                        self.tr("🧠 Reasoning", "🧠 Réflexion")
                                    } else {
                                        format!(
                                            "{} · {}",
                                            self.tr("🧠 Reasoning", "🧠 Réflexion"),
                                            preview_line
                                        )
                                    };
                                    let label_left = header.left() + 24.0;
                                    let label_right =
                                        (pill_rect.left() - 8.0).max(label_left + 16.0);
                                    let title_color = if actively_reasoning {
                                        GOLD
                                    } else {
                                        theme::lerp_color(MUTED, TEXT_SOFT, r_hover_t)
                                    };
                                    let label_galley = truncate_text_to_px(
                                        ui.painter(),
                                        &title_text,
                                        if actively_reasoning {
                                            theme::semibold(11.5)
                                        } else {
                                            egui::FontId::proportional(12.0)
                                        },
                                        title_color,
                                        label_right - label_left,
                                    );
                                    let label_clip = egui::Rect::from_min_max(
                                        egui::pos2(label_left, header.top()),
                                        egui::pos2(label_right, header.bottom()),
                                    );
                                    ui.painter().with_clip_rect(label_clip).galley(
                                        egui::pos2(
                                            label_left,
                                            header.center().y - label_galley.size().y * 0.5,
                                        ),
                                        label_galley,
                                        title_color,
                                    );
                                    ui.painter().rect_filled(pill_rect, 5.0, BASE);
                                    ui.painter().galley(
                                        egui::pos2(
                                            pill_rect.left() + 8.0,
                                            pill_rect.center().y - btn_galley.size().y / 2.0,
                                        ),
                                        btn_galley,
                                        if response.hovered() { TEXT } else { MUTED },
                                    );
                                    if response.clicked() {
                                        self.live_reasoning_expanded = !expanded;
                                    }
                                    if expanded {
                                        let tail: String = self
                                            .stream_reasoning
                                            .chars()
                                            .rev()
                                            .take(6000)
                                            .collect::<Vec<_>>()
                                            .into_iter()
                                            .rev()
                                            .collect();
                                        egui::Frame::NONE
                                            .fill(egui::Color32::from_rgb(0x13, 0x13, 0x16))
                                            .inner_margin(egui::Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                egui::ScrollArea::vertical()
                                                    .id_salt("live-reasoning-scroll")
                                                    .max_height(220.0)
                                                    .stick_to_bottom(true)
                                                    .auto_shrink([false, true])
                                                    .show(ui, |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(tail)
                                                                    .size(12.5)
                                                                    .italics()
                                                                    .color(TEXT_SOFT),
                                                            )
                                                            .wrap(),
                                                        );
                                                        if actively_reasoning {
                                                            ui.scroll_to_cursor(Some(
                                                                egui::Align::BOTTOM,
                                                            ));
                                                        }
                                                    });
                                            });
                                    }
                                });
                            ui.add_space(6.0);
                        }
                        if !self.stream_text.trim().is_empty() {
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Assistant").size(11.0).color(MUTED));
                                ui.add(egui::Spinner::new().size(10.0).color(MUTED));
                            });
                            ui.add_space(2.0);
                            CommonMarkViewer::new().show(ui, &mut self.markdown_cache, &self.stream_text);
                            ui.add_space(8.0);
                        }
                        if self.engines.contains_key(&conversation_id)
                            || (conversation.parent_id.is_some()
                                && conversation.execution_status.as_deref() == Some("running"))
                        {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                                ui.label(
                                    egui::RichText::new(self.tr("Working...", "En cours..."))
                                        .size(12.0)
                                        .color(MUTED),
                                );
                            });
                            ui.add_space(8.0);
                        }
                        if let Some(error) = &self.events_error {
                            if !self.events.is_empty() {
                                ui.add_space(8.0);
                                ui.label(egui::RichText::new(error).size(12.0).color(RED));
                            }
                        }
                        ui.add_space(24.0);
                        let active_stream = self.engines.contains_key(&conversation_id)
                            || !self.stream_text.trim().is_empty()
                            || !self.stream_reasoning.trim().is_empty()
                            || (conversation.parent_id.is_some()
                                && conversation.execution_status.as_deref() == Some("running"));
                        let user_scrolled_up = ui.rect_contains_pointer(chat_rect)
                            && ui.input(|i| i.smooth_scroll_delta.y > 1.5);
                        if user_scrolled_up {
                            self.scroll_at_bottom = false;
                            self.scroll_to_bottom_request = false;
                        }
                        if self.scroll_to_bottom_request || (self.scroll_at_bottom && active_stream)
                        {
                            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                        }
                    });
                });
                if self.scroll_to_bottom_request {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    self.scroll_to_bottom_request = false;
                    self.scroll_at_bottom = true;
                }
            });

        if self.events_offset > 0
            && scroll_output.content_size.y > scroll_output.inner_rect.height() + 120.0
            && scroll_output.state.offset().y < 80.0
            && !self.load_older_request
        {
            if let Some(first) = self.events.first() {
                self.scroll_anchor = Some(first.id.clone());
                self.scroll_anchor_active = true;
            }
            self.load_older_request = true;
        }
        if self.load_older_request {
            self.load_older_request = false;
            self.load_older_events(&conversation_id);
        }
        let active = self.engines.contains_key(&conversation_id)
            || !self.stream_text.trim().is_empty()
            || !self.stream_reasoning.trim().is_empty();
        let near_bottom = scroll_output.state.offset().y + scroll_output.inner_rect.height()
            >= scroll_output.content_size.y - 48.0;
        if near_bottom {
            self.scroll_at_bottom = true;
        } else if !active {
            self.scroll_at_bottom = false;
        }
        let at_bottom = self.scroll_at_bottom;
        if !at_bottom && (!self.events.is_empty() || active) {
            let pill_label = if active {
                self.tr("Return to live stream", "Retour au direct")
            } else {
                self.tr("Return to bottom", "Retour en bas")
            };
            let pill_w = 148.0;
            let pill_h = 32.0;
            let jump = egui::Rect::from_center_size(
                egui::pos2(chat_rect.center().x, chat_rect.bottom() - 24.0),
                egui::vec2(pill_w, pill_h),
            );
            let jump_resp = ui
                .interact(jump, egui::Id::new("chat-jump-bottom"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let shadow_rect = jump.translate(egui::vec2(0.0, 3.0)).expand(1.5);
            ui.painter().rect_filled(
                shadow_rect,
                16.0,
                egui::Color32::from_black_alpha(110),
            );
            ui.painter().rect_filled(
                jump,
                16.0,
                if jump_resp.hovered() {
                    SURFACE_RAISED
                } else {
                    SURFACE
                },
            );
            ui.painter().rect_stroke(
                jump,
                16.0,
                egui::Stroke::new(
                    1.0,
                    if jump_resp.hovered() || active {
                        GOLD
                    } else {
                        BORDER_STRONG
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if active {
                ui.painter().circle_filled(
                    egui::pos2(jump.left() + 16.0, jump.center().y),
                    3.5,
                    GOLD,
                );
            }
            ui.painter().text(
                egui::pos2(
                    jump.center().x - 6.0 + if active { 4.0 } else { 0.0 },
                    jump.center().y,
                ),
                egui::Align2::CENTER_CENTER,
                pill_label,
                theme::semibold(11.5),
                if jump_resp.hovered() { TEXT } else { TEXT_SOFT },
            );
            theme::chevron(
                ui.painter(),
                egui::pos2(jump.right() - 16.0, jump.center().y + 0.5),
                8.5,
                if jump_resp.hovered() || active {
                    GOLD
                } else {
                    TEXT_SOFT
                },
                theme::Chevron::Down,
            );
            if jump_resp.clicked() {
                self.scroll_to_bottom_request = true;
            }
        }

        let composer_top_y = if queue_bar_h > 0.0 {
            rect.bottom() - composer_height + 4.0
        } else {
            rect.bottom() - base_composer_h + 6.0
        };
        let dock_bottom_y = composer_top_y - folder_banner_h;

        // Folder access requests emitted by the agent: Accept grants the folder to this
        // conversation (read/write), Decline drops the request.
        if folder_banner_h > 0.0 {
            let composer_width = content_width.min(rect.width() - 32.0);
            let composer_left = rect.left() + (rect.width() - composer_width) / 2.0;
            let requests = self.folder_requests.clone();
            let mut accept: Option<String> = None;
            let mut decline: Option<String> = None;
            for (idx, request) in requests.iter().enumerate() {
                let row_top = dock_bottom_y + idx as f32 * 52.0;
                let row_rect = egui::Rect::from_min_size(
                    egui::pos2(composer_left, row_top),
                    egui::vec2(composer_width, 52.0),
                );
                let mut row_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(row_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                row_ui.set_clip_rect(row_rect);
                let top_radius = if tasks_h > 1.0 && idx == 0 { 0 } else if idx == 0 { 12 } else { 0 };
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, GOLD))
                    .corner_radius(egui::CornerRadius {
                        nw: top_radius,
                        ne: top_radius,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(&mut row_ui, |ui| {
                        ui.set_width((row_rect.width() - 24.0).max(80.0));
                        ui.set_max_width((row_rect.width() - 24.0).max(80.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("📁").size(14.0).color(GOLD),
                            );
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "The agent asks access to:",
                                    "L'agent demande l'accès à :",
                                ))
                                .size(11.0)
                                .color(TEXT_SOFT),
                            );
                            ui.label(
                                egui::RichText::new(ellipsize(&request.path, 46))
                                    .size(11.0)
                                    .monospace()
                                    .color(TEXT),
                            )
                            .on_hover_text(&request.path);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            egui::RichText::new(self.tr("Decline", "Refuser"))
                                                .color(MUTED),
                                        )
                                        .clicked()
                                    {
                                        decline = Some(request.path.clone());
                                    }
                                    if ui
                                        .small_button(
                                            egui::RichText::new(self.tr("Accept", "Accepter"))
                                                .color(GOLD),
                                        )
                                        .clicked()
                                    {
                                        accept = Some(request.path.clone());
                                    }
                                },
                            );
                        });
                        if !request.reason.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(ellipsize(&request.reason, 90))
                                        .size(10.0)
                                        .color(DIM),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&request.reason);
                        }
                    });
            }
            if let Some(path) = accept {
                self.accept_folder_request(&conversation_id, &path);
            }
            if let Some(path) = decline {
                let _ = store::clear_folder_request(&conversation_id, &path);
                self.folder_requests = store::read_folder_requests(&conversation_id);
                self.toast(
                    self.tr("Folder access declined.", "Accès au dossier refusé."),
                    false,
                );
            }
        }

        if tasks_h > 1.0 {
            let composer_width = content_width.min(rect.width() - 32.0);
            let composer_left = rect.left() + (rect.width() - composer_width) / 2.0;
            let mut active_stack_top_y = dock_bottom_y;

            if let Some(q) = self.pending_question.clone() {
                let anim_t = (self.question_anim_start.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
                if anim_t < 1.0 {
                    ui.ctx().request_repaint();
                }
                let slide_y = (1.0 - theme::ease_out_cubic(anim_t)) * 6.0;
                let q_h = question_card_h.max(120.0);
                let q_top_y = (dock_bottom_y - q_h + slide_y).min(dock_bottom_y - 40.0);
                active_stack_top_y = q_top_y;
                let panel_rect = egui::Rect::from_min_max(
                    egui::pos2(composer_left, q_top_y),
                    egui::pos2(composer_left + composer_width, dock_bottom_y),
                );
                let mut panel_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                panel_ui.set_clip_rect(panel_rect);
                let mut chosen_answer: Option<String> = None;
                let ai_options = store::normalize_question_options(q.options.clone());
                let total_props = ai_options.len() + 1;
                let top_radius = if self.tasks.is_empty() { 12 } else { 0 };
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.2, GOLD.gamma_multiply(0.65)))
                    .corner_radius(egui::CornerRadius {
                        nw: top_radius,
                        ne: top_radius,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(&mut panel_ui, |ui| {
                        ui.set_width((panel_rect.width() - 28.0).max(120.0));
                        egui::ScrollArea::vertical()
                            .max_height((panel_rect.height() - 20.0).max(32.0))
                            .id_salt(("question-popup-scroll", &q.id))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (badge_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(18.0, 18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        badge_rect.center(),
                                        9.0,
                                        GOLD.gamma_multiply(0.22),
                                    );
                                    ui.painter().text(
                                        badge_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "?",
                                        egui::FontId::proportional(11.5),
                                        GOLD,
                                    );
                                    let is_director_conflict = q
                                        .context
                                        .to_ascii_lowercase()
                                        .contains("contradiction")
                                        || q.context.to_ascii_lowercase().contains("directeur")
                                        || q.context.to_ascii_lowercase().contains("director");
                                    let title = if is_director_conflict {
                                        self.tr(
                                            "Director AI — Conflict Resolution",
                                            "Directeur IA — Arbitrage de contradiction",
                                        )
                                    } else {
                                        self.tr("AI Question", "Question de l'IA")
                                    };
                                    ui.label(
                                        egui::RichText::new(title)
                                            .size(11.5)
                                            .strong()
                                            .color(GOLD),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "• {} {} ({} IA + 1 {})",
                                            total_props,
                                            self.tr("options", "propositions"),
                                            ai_options.len(),
                                            self.tr("free prompt", "libre"),
                                        ))
                                        .size(10.5)
                                        .color(MUTED),
                                    );
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(&q.question)
                                        .size(12.8)
                                        .strong()
                                        .color(TEXT),
                                );
                                if !q.context.trim().is_empty() {
                                    ui.add_space(2.0);
                                    ui.label(
                                        egui::RichText::new(q.context.trim())
                                            .size(11.2)
                                            .color(TEXT_SOFT),
                                    );
                                }
                                ui.add_space(6.0);

                                // Render 2..=5 AI-selected options
                                for (idx, opt_text) in ai_options.iter().enumerate() {
                                    let row_w = ui.available_width();
                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        egui::vec2(row_w, 28.0),
                                        egui::Sense::click(),
                                    );
                                    let row_resp = row_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(opt_text);
                                    let hov_t = ui.ctx().animate_bool_with_time(
                                        egui::Id::new(("q-opt-hov", &q.id, idx)),
                                        row_resp.hovered(),
                                        0.12,
                                    );
                                    let fill = egui::Color32::from_rgba_unmultiplied(
                                        SURFACE_RAISED.r()
                                            + ((BORDER_STRONG.r().saturating_sub(SURFACE_RAISED.r()))
                                                as f32
                                                * hov_t) as u8,
                                        SURFACE_RAISED.g()
                                            + ((BORDER_STRONG.g().saturating_sub(SURFACE_RAISED.g()))
                                                as f32
                                                * hov_t) as u8,
                                        SURFACE_RAISED.b()
                                            + ((BORDER_STRONG.b().saturating_sub(SURFACE_RAISED.b()))
                                                as f32
                                                * hov_t) as u8,
                                        255,
                                    );
                                    let stroke_col = if row_resp.hovered() {
                                        GOLD
                                    } else {
                                        BORDER_STRONG
                                    };
                                    ui.painter().rect_filled(row_rect, 8.0, fill);
                                    ui.painter().rect_stroke(
                                        row_rect,
                                        8.0,
                                        egui::Stroke::new(1.0, stroke_col),
                                        egui::StrokeKind::Inside,
                                    );
                                    let num_rect = egui::Rect::from_center_size(
                                        egui::pos2(row_rect.left() + 15.0, row_rect.center().y),
                                        egui::vec2(18.0, 18.0),
                                    );
                                    ui.painter().rect_filled(
                                        num_rect,
                                        5.0,
                                        GOLD.gamma_multiply(if row_resp.hovered() {
                                            0.28
                                        } else {
                                            0.14
                                        }),
                                    );
                                    ui.painter().text(
                                        num_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        format!("{}", idx + 1),
                                        egui::FontId::proportional(10.5),
                                        GOLD,
                                    );
                                    let opt_left = row_rect.left() + 31.0;
                                    let opt_right =
                                        (row_rect.right() - 10.0).max(opt_left + 16.0);
                                    let opt_color =
                                        if row_resp.hovered() { TEXT } else { TEXT_SOFT };
                                    let opt_galley = truncate_text_to_px(
                                        ui.painter(),
                                        opt_text,
                                        egui::FontId::proportional(11.8),
                                        opt_color,
                                        opt_right - opt_left,
                                    );
                                    let opt_clip = egui::Rect::from_min_max(
                                        egui::pos2(opt_left, row_rect.top()),
                                        egui::pos2(opt_right, row_rect.bottom()),
                                    );
                                    ui.painter().with_clip_rect(opt_clip).galley(
                                        egui::pos2(
                                            opt_left,
                                            row_rect.center().y - opt_galley.size().y * 0.5,
                                        ),
                                        opt_galley,
                                        opt_color,
                                    );
                                    if row_resp.clicked() {
                                        chosen_answer = Some(opt_text.clone());
                                    }
                                    ui.add_space(4.0);
                                }

                                // Render the final proposition (N+1, making 3..=6 total): free-form user prompt
                                let custom_idx = ai_options.len() + 1;
                                let placeholder = if q.custom_placeholder.trim().is_empty() {
                                    self.tr(
                                        "Or type your own instruction freely…",
                                        "Ou saisissez librement votre propre réponse comme un prompt…",
                                    )
                                } else {
                                    q.custom_placeholder.clone()
                                };
                                ui.horizontal(|ui| {
                                    let (num_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(20.0, 26.0),
                                        egui::Sense::hover(),
                                    );
                                    let pill = egui::Rect::from_center_size(
                                        num_rect.center(),
                                        egui::vec2(18.0, 18.0),
                                    );
                                    ui.painter().rect_filled(
                                        pill,
                                        5.0,
                                        BORDER_STRONG.gamma_multiply(0.55),
                                    );
                                    ui.painter().text(
                                        pill.center(),
                                        egui::Align2::CENTER_CENTER,
                                        format!("{custom_idx}"),
                                        egui::FontId::proportional(10.5),
                                        TEXT_SOFT,
                                    );
                                    let send_btn_w = 84.0;
                                    let input_w = (ui.available_width() - send_btn_w - 8.0).max(80.0);
                                    let edit_resp = ui.add_sized(
                                        [input_w, 26.0],
                                        egui::TextEdit::singleline(&mut self.question_custom_input)
                                            .hint_text(placeholder)
                                            .font(egui::FontId::proportional(11.8)),
                                    );
                                    let can_send = !self.question_custom_input.trim().is_empty();
                                    let enter_pressed = edit_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        && can_send;
                                    let (btn_rect, btn_resp) = ui.allocate_exact_size(
                                        egui::vec2(send_btn_w, 26.0),
                                        egui::Sense::click(),
                                    );
                                    let btn_resp = if can_send {
                                        btn_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                                    } else {
                                        btn_resp
                                    };
                                    ui.painter().rect_filled(
                                        btn_rect,
                                        7.0,
                                        if can_send {
                                            if btn_resp.hovered() {
                                                GOLD
                                            } else {
                                                GOLD.gamma_multiply(0.85)
                                            }
                                        } else {
                                            SURFACE_RAISED
                                        },
                                    );
                                    ui.painter().text(
                                        btn_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        self.tr("Send ↵", "Envoyer ↵"),
                                        egui::FontId::proportional(11.2),
                                        if can_send { BASE } else { MUTED },
                                    );
                                    if (btn_resp.clicked() && can_send) || enter_pressed {
                                        chosen_answer =
                                            Some(self.question_custom_input.trim().to_string());
                                    }
                                });
                            });
                    });
                if let Some(answer) = chosen_answer {
                    self.submit_question_answer(&conversation_id, answer);
                }
            }

            if !self.tasks.is_empty() {
                let effective_todo_h = if self.pending_question.is_some() {
                    todo_bar_h.max(30.0)
                } else {
                    tasks_h.max(30.0)
                };
                let panel_rect = egui::Rect::from_min_max(
                    egui::pos2(composer_left, active_stack_top_y - effective_todo_h),
                    egui::pos2(composer_left + composer_width, active_stack_top_y),
                );
                let mut panel_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                panel_ui.set_clip_rect(panel_rect);
                egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(egui::CornerRadius {
                        nw: 12,
                        ne: 12,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(&mut panel_ui, |ui| {
                        ui.set_width(panel_rect.width() - 24.0);
                        let done = self.tasks.iter().filter(|task| task.status == "done").count();
                        let total = self.tasks.len();
                        let header_rect = egui::Rect::from_min_size(
                            ui.cursor().left_top(),
                            egui::vec2(ui.available_width(), 20.0),
                        );
                        let header = ui.interact(
                            header_rect,
                            egui::Id::new("tasks-header"),
                            egui::Sense::click(),
                        );
                        let hdr_text = format!(
                            "{} / {} {}",
                            done,
                            total,
                            self.tr("tasks completed", "tâches terminées")
                        );
                        let hdr_right = (header_rect.right() - 20.0).max(header_rect.left() + 16.0);
                        let hdr_galley = truncate_text_to_px(
                            ui.painter(),
                            &hdr_text,
                            egui::FontId::proportional(11.5),
                            TEXT_SOFT,
                            hdr_right - header_rect.left(),
                        );
                        let hdr_clip = egui::Rect::from_min_max(
                            header_rect.left_top(),
                            egui::pos2(hdr_right, header_rect.bottom()),
                        );
                        ui.painter().with_clip_rect(hdr_clip).galley(
                            egui::pos2(
                                header_rect.left(),
                                header_rect.center().y - hdr_galley.size().y * 0.5,
                            ),
                            hdr_galley,
                            TEXT_SOFT,
                        );
                        let show_collapsed =
                            self.tasks_collapsed || self.pending_question.is_some();
                        theme::chevron(
                            ui.painter(),
                            egui::pos2(header_rect.right() - 8.0, header_rect.center().y),
                            8.0,
                            MUTED,
                            if show_collapsed {
                                theme::Chevron::Right
                            } else {
                                theme::Chevron::Down
                            },
                        );
                        if header.clicked() {
                            if self.pending_question.is_some() {
                                let prev = self.tasks_collapsed_before_question.unwrap_or(false);
                                self.tasks_collapsed_before_question = Some(!prev);
                            } else {
                                self.tasks_collapsed = !self.tasks_collapsed;
                            }
                        }
                        if !show_collapsed {
                            ui.add_space(22.0);
                            egui::ScrollArea::vertical()
                                .max_height((effective_todo_h - 38.0).max(0.0))
                                .id_salt("tasks-list")
                                .show(ui, |ui| {
                                    for task in self.tasks.clone() {
                                        // Date badge: shows when the task was added, and when it
                                        // was finished once it is done. Previously the panel had
                                        // no notion of time at all.
                                        let stamp = match task.status.as_str() {
                                            "done" => task
                                                .finished_at
                                                .as_deref()
                                                .map(|when| format!("✓ {}", short_time(when))),
                                            _ => task.created_at.as_deref().map(short_time),
                                        };
                                        let stamp_galley = stamp.map(|text| {
                                            ui.painter().layout_no_wrap(
                                                text,
                                                egui::FontId::proportional(10.0),
                                                MUTED,
                                            )
                                        });
                                        let raw_stamp_w = stamp_galley
                                            .as_ref()
                                            .map_or(0.0, |galley| galley.size().x + 10.0);
                                        let (row, row_resp) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), 18.0),
                                            egui::Sense::hover(),
                                        );
                                        let show_stamp = row.width() > raw_stamp_w + 64.0;
                                        let stamp_w = if show_stamp { raw_stamp_w } else { 0.0 };
                                        let box_rect = egui::Rect::from_center_size(
                                            egui::pos2(row.left() + 7.0, row.center().y),
                                            egui::vec2(12.0, 12.0),
                                        );
                                        match task.status.as_str() {
                                            "done" => {
                                                ui.painter().rect_filled(box_rect, 2.0, GREEN);
                                                theme::check(
                                                    ui.painter(),
                                                    box_rect.center(),
                                                    8.0,
                                                    BASE,
                                                );
                                            }
                                            "in_progress" => {
                                                ui.painter().circle_stroke(
                                                    box_rect.center(),
                                                    6.0,
                                                    egui::Stroke::new(1.3, GOLD),
                                                );
                                                ui.painter().circle_filled(
                                                    box_rect.center(),
                                                    2.5,
                                                    GOLD,
                                                );
                                            }
                                            _ => {
                                                ui.painter().rect_stroke(
                                                    box_rect,
                                                    2.0,
                                                    egui::Stroke::new(1.2, BORDER_STRONG),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                        }
                                        let text_left = row.left() + 20.0;
                                        let text_right =
                                            (row.right() - stamp_w - 6.0).max(text_left + 12.0);
                                        let text_color = if task.status == "done" {
                                            MUTED
                                        } else {
                                            TEXT_SOFT
                                        };
                                        let text_galley = truncate_text_to_px(
                                            ui.painter(),
                                            &task.text,
                                            egui::FontId::proportional(11.5),
                                            text_color,
                                            text_right - text_left,
                                        );
                                        let text_clip = egui::Rect::from_min_max(
                                            egui::pos2(text_left, row.top()),
                                            egui::pos2(text_right, row.bottom()),
                                        );
                                        ui.painter().with_clip_rect(text_clip).galley(
                                            egui::pos2(
                                                text_left,
                                                row.center().y - text_galley.size().y * 0.5,
                                            ),
                                            text_galley,
                                            text_color,
                                        );
                                        row_resp.on_hover_text(&task.text);
                                        if show_stamp {
                                            if let Some(galley) = stamp_galley {
                                                let pos = egui::pos2(
                                                    row.right() - stamp_w + 4.0,
                                                    row.center().y - galley.size().y / 2.0,
                                                );
                                                ui.painter().galley(pos, galley, MUTED);
                                            }
                                        }
                                    }
                                });
                        }
                    });
            }
        }
        let composer_width = content_width.min(rect.width() - 32.0);
        let composer_left = rect.left() + (rect.width() - composer_width) / 2.0;
        let q_snapshot = self
            .queued_prompts
            .get(&conversation_id)
            .cloned()
            .unwrap_or_default();
        if !q_snapshot.is_empty() {
            let q_rect = egui::Rect::from_min_size(
                egui::pos2(composer_left, rect.bottom() - composer_height + 4.0),
                egui::vec2(composer_width, queue_bar_h - 4.0),
            );
            let mut q_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(q_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            egui::Frame::NONE
                .fill(SURFACE_RAISED)
                .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(&mut q_ui, |ui| {
                    ui.set_width(q_rect.width() - 24.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "⏳ File d'attente ({}) — envoi automatique à la fin du tour",
                                q_snapshot.len()
                            ))
                            .font(theme::semibold(11.0))
                            .color(GOLD),
                        );
                        if ui.small_button("Tout vider").clicked() {
                            self.queued_prompts.remove(&conversation_id);
                        }
                    });
                    let mut remove_idx: Option<usize> = None;
                    let mut move_up_idx: Option<usize> = None;
                    let mut send_now_idx: Option<usize> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("queued-prompts-scroll")
                        .max_height((queue_bar_h - 32.0).max(24.0))
                        .show(ui, |ui| {
                            for (qi, q_msg) in q_snapshot.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("#{}", qi + 1))
                                            .size(11.0)
                                            .monospace()
                                            .color(GOLD),
                                    );
                                    ui.label(
                                        egui::RichText::new(ellipsize(
                                            &q_msg.replace('\n', " "),
                                            62,
                                        ))
                                        .size(11.5)
                                        .color(TEXT_SOFT),
                                    );
                                    if qi > 0 && ui.small_button("↑").clicked() {
                                        move_up_idx = Some(qi);
                                    }
                                    if ui
                                        .small_button("⚡")
                                        .on_hover_text("Interrompre et envoyer immédiatement")
                                        .clicked()
                                    {
                                        send_now_idx = Some(qi);
                                    }
                                    if ui.small_button("✕").clicked() {
                                        remove_idx = Some(qi);
                                    }
                                });
                            }
                        });
                    if let Some(i) = move_up_idx {
                        if let Some(list) = self.queued_prompts.get_mut(&conversation_id) {
                            if i > 0 && i < list.len() {
                                list.swap(i - 1, i);
                            }
                        }
                    }
                    if let Some(i) = remove_idx {
                        if let Some(list) = self.queued_prompts.get_mut(&conversation_id) {
                            if i < list.len() {
                                list.remove(i);
                            }
                        }
                    }
                    if let Some(i) = send_now_idx {
                        let maybe_msg = self
                            .queued_prompts
                            .get_mut(&conversation_id)
                            .and_then(|list| {
                                if i < list.len() {
                                    Some(list.remove(i))
                                } else {
                                    None
                                }
                            });
                        if let Some(msg) = maybe_msg {
                            if self.engines.contains_key(&conversation_id) {
                                self.pause(conversation_id.clone());
                            }
                            self.send_message(conversation_id.clone(), msg);
                        }
                    }
                });
        }

        let target_composer_rect = egui::Rect::from_min_size(
            egui::pos2(
                composer_left,
                rect.bottom() - base_composer_h + 2.0,
            ),
            egui::vec2(composer_width, base_composer_h - 32.0),
        );
        let composer_rect = if let Some((from_rect, started)) = self.composer_morph_from {
            let raw_t = (started.elapsed().as_secs_f32() / 0.34).clamp(0.0, 1.0);
            let t = theme::ease_out_cubic(raw_t);
            if raw_t < 1.0 {
                ui.ctx().request_repaint();
            } else {
                self.composer_morph_from = None;
            }
            theme::lerp_rect(from_rect, target_composer_rect, t)
        } else {
            target_composer_rect
        };
        if self.btw_open || !self.matching_slash_items(&self.chat_input).is_empty() {
            egui::Area::new(egui::Id::new("chat-slash-and-btw-overlay"))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(egui::pos2(composer_rect.left(), composer_rect.top() - 6.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |overlay_ui| {
                    self.draw_slash_popup_and_btw(overlay_ui, false, composer_rect.width() + 32.0);
                });
        }
        self.last_composer_rect = Some(composer_rect);
        let input_id = egui::Id::new("chat-input");
        let focused = ui.memory(|m| m.has_focus(input_id));
        let focus_t = theme::animate_hover(
            ui.ctx(),
            egui::Id::new("conv-composer-focus"),
            focused,
        );
        let conv_card_border = theme::lerp_color(BORDER, BORDER_STRONG, focus_t);
        let mut composer_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(composer_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let composer_top_radius = if (tasks_h > 1.0 || folder_banner_h > 0.0) && queue_bar_h == 0.0
        {
            0
        } else {
            14
        };
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0 + 0.3 * focus_t, conv_card_border))
            .corner_radius(egui::CornerRadius {
                nw: composer_top_radius,
                ne: composer_top_radius,
                sw: 14,
                se: 14,
            })
            .inner_margin(egui::Margin::symmetric(16, 14))
            .show(&mut composer_ui, |ui| {
                ui.set_width(composer_rect.width() - 32.0);
                self.draw_composer_image_strip(ui, false);
                let alt_enter = if focused && ui.input(|i| i.modifiers.alt) {
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::Enter))
                } else {
                    false
                };
                if alt_enter
                    && (!self.chat_input.trim().is_empty() || !self.current_images().is_empty())
                {
                    self.queue_chat_prompt();
                }
                let enter = if focused && !ui.input(|i| i.modifiers.shift) && !ui.input(|i| i.modifiers.alt) {
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                } else {
                    false
                };
                let chat_hint = self.tr(
                    "Ask a question or describe a change…",
                    "Posez une question ou décrivez une modification…",
                );
                let input_font = egui::FontId::proportional(INPUT_FONT_SIZE);
                let text_edit = egui::TextEdit::multiline(&mut self.chat_input)
                    .id(input_id)
                    .frame(egui::Frame::NONE)
                    .hint_text(
                        egui::RichText::new(chat_hint)
                            .color(DIM)
                            .size(INPUT_FONT_SIZE),
                    )
                    .desired_rows(INPUT_MIN_LINES as usize)
                    .desired_width(f32::INFINITY)
                    .font(input_font);
                egui::ScrollArea::vertical()
                    .id_salt("chat-input-scroll")
                    .auto_shrink([false, true])
                    .max_height(INPUT_MAX_LINES * INPUT_LINE_H)
                    .show(ui, |ui| {
                        ui.add(text_edit);
                    });
                ui.add_space(6.0);
                let (actions_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 30.0),
                    egui::Sense::hover(),
                );
                let mut actions = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(actions_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                actions.spacing_mut().item_spacing.x = 8.0;

                // ── Right controls first to reserve exact right_reserved_w (UI-CODE-19) ──
                let send_rect = egui::Rect::from_center_size(
                    egui::pos2(actions_rect.right() - 15.0, actions_rect.center().y),
                    egui::vec2(30.0, 30.0),
                );
                let mic_rect = self.draw_voice_dictation_button(
                    &mut actions,
                    "chat-mic-btn",
                    false,
                    egui::pos2(send_rect.left() - 22.0, actions_rect.center().y),
                );
                let live_rect = self.draw_live_mode_button(
                    &mut actions,
                    "chat-live-btn",
                    mic_rect.left() - 6.0,
                    actions_rect.center().y,
                );
                let right_reserved_w = (actions_rect.right() - live_rect.left() + 8.0).max(0.0);
                let left_limit_x =
                    (actions_rect.right() - right_reserved_w).max(actions_rect.left() + 112.0);

                // ── Left controls: `[+]`, `[Model ▾]`, `[Effort : Élevé ▾]`, `[Enhance]` ──
                let plus_rect = egui::Rect::from_center_size(
                    egui::pos2(actions_rect.left() + 14.0, actions_rect.center().y),
                    egui::vec2(28.0, 28.0),
                );
                let plus_resp = actions
                    .interact(plus_rect, egui::Id::new("chat-attach"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr(
                        "Add files, folder, URL or image (+)",
                        "Ajouter des fichiers, un dossier, une URL ou une image (+)",
                    ));
                let plus_active = plus_resp.hovered() || self.composer_menu_open.is_some();
                actions.painter().rect_filled(
                    plus_rect,
                    7.0,
                    egui::Color32::from_rgb(0x22, 0x22, 0x20),
                );
                actions.painter().rect_stroke(
                    plus_rect,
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
                theme::plus(actions.painter(), plus_rect, TEXT, 12.0);
                if plus_resp.clicked() {
                    if self.composer_menu_open.is_some() {
                        self.composer_menu_open = None;
                    } else {
                        self.composer_menu_open = Some(plus_rect.left_top());
                    }
                }
                self.draw_composer_plus_menu(ui.ctx(), plus_rect);

                let model_left = plus_rect.right() + 8.0;
                let avail_after_add = (left_limit_x - model_left).max(76.0);
                let model_max_w = if avail_after_add > 240.0 {
                    (avail_after_add - 130.0).clamp(110.0, 220.0)
                } else {
                    avail_after_add
                };
                let model_rect = self.draw_model_selector_pill(
                    &mut actions,
                    "chat-model-pill",
                    model_left,
                    actions_rect.center().y,
                    model_max_w,
                );
                let effort_left = model_rect.right() + 8.0;
                let effort_avail = (left_limit_x - effort_left).max(0.0);
                let effort_rect = self.draw_effort_selector_pill(
                    &mut actions,
                    "chat-effort-pill",
                    effort_left,
                    actions_rect.center().y,
                    effort_avail,
                );
                let enhance_left = if effort_rect.width() > 0.0 {
                    effort_rect.right() + 8.0
                } else {
                    model_rect.right() + 8.0
                };
                let enhance_avail = (left_limit_x - enhance_left).max(0.0);
                let enhance_rect = self.draw_prompt_enhancer_pill(
                    &mut actions,
                    "chat-enhance-pill",
                    false,
                    enhance_left,
                    actions_rect.center().y,
                    enhance_avail,
                );

                let can_send = (!self.chat_input.trim().is_empty()
                    || !self.current_images().is_empty())
                    && !self.sending;
                let running = self.engines.contains_key(&conversation_id);
                if running && can_send {
                    let q_btn_gal = actions.painter().layout_no_wrap(
                        "+ File".to_string(),
                        egui::FontId::proportional(11.5),
                        GOLD,
                    );
                    let q_left = if enhance_rect.width() > 0.0 {
                        enhance_rect.right() + 8.0
                    } else if effort_rect.width() > 0.0 {
                        effort_rect.right() + 8.0
                    } else {
                        model_rect.right() + 8.0
                    };
                    let q_w = q_btn_gal.size().x + 16.0;
                    if q_left + q_w <= left_limit_x {
                        let q_btn_rect = egui::Rect::from_min_size(
                            egui::pos2(q_left, actions_rect.center().y - 14.0),
                            egui::vec2(q_w, 28.0),
                        );
                        let q_btn_resp = actions
                            .interact(q_btn_rect, egui::Id::new("chat-queue-btn"), egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Ajouter à la file d'attente (Alt+Entrée ou /queue)");
                        actions.painter().rect_filled(
                            q_btn_rect,
                            6.0,
                            if q_btn_resp.hovered() { SURFACE_RAISED } else { BASE },
                        );
                        actions.painter().rect_stroke(
                            q_btn_rect,
                            6.0,
                            egui::Stroke::new(1.0, GOLD),
                            egui::StrokeKind::Inside,
                        );
                        actions.painter().galley(
                            egui::pos2(
                                q_btn_rect.left() + 8.0,
                                q_btn_rect.center().y - q_btn_gal.size().y / 2.0,
                            ),
                            q_btn_gal,
                            GOLD,
                        );
                        if q_btn_resp.clicked() {
                            self.queue_chat_prompt();
                        }
                    }
                }

                if running && !self.chat_input.trim_start().starts_with('/') {
                    let stop_resp = actions
                        .interact(send_rect, egui::Id::new("chat-stop"), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let stop_t = theme::animate_hover(
                        actions.ctx(),
                        egui::Id::new("chat-stop-hover"),
                        stop_resp.hovered(),
                    );
                    actions.painter().circle_filled(
                        send_rect.center(),
                        14.0,
                        theme::lerp_color(SURFACE_RAISED, BORDER_STRONG, stop_t),
                    );
                    actions.painter().circle_stroke(
                        send_rect.center(),
                        14.0,
                        egui::Stroke::new(1.4, theme::lerp_color(MUTED, TEXT, stop_t)),
                    );
                    actions.painter().rect_filled(
                        egui::Rect::from_center_size(send_rect.center(), egui::vec2(9.0, 9.0)),
                        2.0,
                        theme::lerp_color(MUTED, TEXT, stop_t),
                    );
                    if stop_resp.clicked() {
                        self.pause(conversation_id.clone());
                        self.toast(
                            self.tr("Stopping conversation.", "Arrêt de la conversation."),
                            false,
                        );
                    }
                } else if self.sending {
                    theme::spinner(
                        actions.painter(),
                        send_rect.center(),
                        9.0,
                        GOLD,
                        ui.input(|i| i.time),
                    );
                } else {
                    let send_resp = actions
                        .interact(send_rect, egui::Id::new("chat-send"), egui::Sense::click())
                        .on_hover_cursor(if can_send {
                            egui::CursorIcon::PointingHand
                        } else {
                            egui::CursorIcon::NotAllowed
                        });
                    // UI-CODE-35: Paint disabled Send button visibly distinct when `!can_send`.
                    if can_send {
                        actions.painter().circle_filled(send_rect.center(), 15.0, GOLD);
                    } else {
                        actions.painter().circle_filled(send_rect.center(), 15.0, SURFACE_RAISED);
                        actions.painter().circle_stroke(
                            send_rect.center(),
                            15.0,
                            egui::Stroke::new(1.0, BORDER),
                        );
                    }
                    let c = send_rect.center();
                    let arrow_stroke = egui::Stroke::new(1.9, if can_send { BASE } else { DIM });
                    actions.painter().line_segment(
                        [egui::pos2(c.x, c.y + 5.0), egui::pos2(c.x, c.y - 5.0)],
                        arrow_stroke,
                    );
                    actions.painter().line_segment(
                        [egui::pos2(c.x - 4.2, c.y - 1.0), egui::pos2(c.x, c.y - 5.2)],
                        arrow_stroke,
                    );
                    actions.painter().line_segment(
                        [egui::pos2(c.x + 4.2, c.y - 1.0), egui::pos2(c.x, c.y - 5.2)],
                        arrow_stroke,
                    );
                    if send_resp.clicked() && can_send {
                        let slash_items = self.matching_slash_items(&self.chat_input);
                        if !slash_items.is_empty() {
                            let idx = self.slash_selected_idx.min(slash_items.len() - 1);
                            let (cmd, _, _, fill_only) = &slash_items[idx];
                            if *fill_only {
                                self.chat_input = format!("{cmd} ");
                                self.slash_selected_idx = 0;
                            } else {
                                self.try_execute_slash_command(cmd, false);
                            }
                        } else {
                            self.send_chat();
                        }
                    }
                }

                if enter && can_send {
                    let slash_items = self.matching_slash_items(&self.chat_input);
                    if !slash_items.is_empty() {
                        let idx = self.slash_selected_idx.min(slash_items.len() - 1);
                        let (cmd, _, _, fill_only) = &slash_items[idx];
                        if *fill_only {
                            self.chat_input = format!("{cmd} ");
                            self.slash_selected_idx = 0;
                        } else {
                            self.try_execute_slash_command(cmd, false);
                        }
                    } else {
                        self.send_chat();
                    }
                }
            });

        let raw_path = conversation
            .workspace_working_dir
            .clone()
            .filter(|path| !path.trim().is_empty())
            .or_else(|| self.current_project_dir())
            .unwrap_or_else(|| self.tr("No workspace selected", "Aucun espace de travail"));
        let chip_font = egui::FontId::proportional(11.0);
        let max_chip_w = (composer_rect.width() - 160.0).clamp(120.0, 420.0);
        let path_trunc = truncate_str_to_px(ui.painter(), &raw_path, chip_font.clone(), max_chip_w);
        let chip_galley = ui.painter().layout_no_wrap(path_trunc, chip_font, MUTED);
        let chip_y = (rect.bottom() - 23.0).max(composer_rect.bottom() + 4.0);
        let chip_rect = egui::Rect::from_min_size(
            egui::pos2(composer_rect.left(), chip_y),
            egui::vec2(chip_galley.size().x + 34.0, 22.0),
        );
        let chip_resp = ui
            .interact(
                chip_rect,
                egui::Id::new("conv-bottom-folder-chip"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&raw_path);
        ui.painter().rect_filled(
            chip_rect,
            7.0,
            if chip_resp.hovered() { SURFACE_RAISED } else { SURFACE },
        );
        theme::folder(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(chip_rect.left() + 12.0, chip_rect.center().y),
                egui::vec2(12.0, 12.0),
            ),
            if chip_resp.hovered() { GOLD } else { MUTED },
            false,
        );
        ui.painter().galley(
            egui::pos2(chip_rect.left() + 22.0, chip_rect.center().y - chip_galley.size().y / 2.0),
            chip_galley,
            if chip_resp.hovered() { TEXT } else { MUTED },
        );
        if chip_resp.clicked() {
            let anchor = egui::pos2(chip_rect.left(), (chip_rect.top() - 290.0).max(48.0));
            if self.project_menu_open.is_some() {
                self.project_menu_open = None;
                self.project_submenu = None;
            } else {
                self.branch_menu_open = None;
                self.open_project_menu(anchor, None);
            }
        }

        // Branch pill next to workspace chip in conversation footer
        let raw_branch = if self.active_git_branch.trim().is_empty() {
            "main"
        } else {
            self.active_git_branch.trim()
        };
        let br_font = egui::FontId::monospace(11.0);
        let br_trunc = truncate_str_to_px(ui.painter(), raw_branch, br_font.clone(), 110.0);
        let br_gal = ui.painter().layout_no_wrap(br_trunc, br_font, TEXT_SOFT);
        let br_rect = egui::Rect::from_min_size(
            egui::pos2(chip_rect.right() + 6.0, chip_y),
            egui::vec2((br_gal.size().x + 42.0).clamp(76.0, 160.0), 22.0),
        );
        let br_resp = ui
            .interact(
                br_rect,
                egui::Id::new("conv-bottom-branch-chip"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Branche Git : {raw_branch}"));
        let br_hov = br_resp.hovered() || self.branch_menu_open.is_some();
        ui.painter().rect_filled(
            br_rect,
            7.0,
            if br_hov { SURFACE_RAISED } else { SURFACE },
        );
        theme::git_branch_icon(
            ui.painter(),
            egui::Rect::from_center_size(
                egui::pos2(br_rect.left() + 12.0, br_rect.center().y),
                egui::vec2(11.5, 11.5),
            ),
            if br_hov { GOLD } else { MUTED },
        );
        ui.painter().galley(
            egui::pos2(br_rect.left() + 22.0, br_rect.center().y - br_gal.size().y / 2.0),
            br_gal,
            if br_hov { TEXT } else { MUTED },
        );
        ui.painter().text(
            egui::pos2(br_rect.right() - 10.0, br_rect.center().y),
            egui::Align2::CENTER_CENTER,
            "▾",
            egui::FontId::proportional(9.5),
            if br_hov { GOLD } else { MUTED },
        );
        if br_resp.clicked() {
            if self.branch_menu_open.is_some() {
                self.branch_menu_open = None;
            } else {
                self.project_menu_open = None;
                self.project_submenu = None;
                self.refresh_project_branches();
                self.branch_menu_search.clear();
                let anchor = egui::pos2(br_rect.left(), (br_rect.top() - 240.0).max(48.0));
                self.branch_menu_open = Some(anchor);
                self.branch_menu_just_opened = true;
            }
        }
    }
}
