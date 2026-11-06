use super::*;

impl DesktopApp {
    pub(super) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        let width = if self.prefs.collapsed {
            SIDEBAR_COLLAPSED_W
        } else {
            self.left_sidebar_width.clamp(210.0, 320.0)
        };
        let rect = ui.max_rect();
        ui.shrink_clip_rect(rect);
        let sidebar_bg = egui::Color32::from_rgb(0x10, 0x10, 0x0F);
        let sidebar_border = egui::Color32::from_rgb(0x20, 0x20, 0x1E);
        ui.painter().rect_filled(rect, 0.0, sidebar_bg);
        ui.painter().vline(
            rect.right() - 0.5,
            rect.y_range(),
            egui::Stroke::new(1.0, sidebar_border),
        );
        let collapsed = self.prefs.collapsed;
        let mut y = rect.top();

        // Top Bar: Flowy Logo + "MashFlow"
        let header = egui::Rect::from_min_size(rect.left_top(), egui::vec2(width, 48.0));
        let hovered = ui.rect_contains_pointer(header);
        if collapsed {
            if hovered {
                let toggle = egui::Rect::from_center_size(header.center(), egui::vec2(28.0, 28.0));
                let response = ui
                    .interact(toggle, egui::Id::new("expand-sidebar"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    ui.painter().rect_filled(toggle, 6.0, SURFACE_RAISED);
                }
                theme::sidebar_toggle(
                    ui.painter(),
                    egui::Rect::from_center_size(toggle.center(), egui::vec2(16.0, 14.0)),
                    if response.hovered() { TEXT } else { MUTED },
                );
                if response.clicked() {
                    self.prefs.collapsed = false;
                    self.save_prefs();
                }
            } else {
                let logo_rect = egui::Rect::from_center_size(header.center(), egui::vec2(22.0, 22.0));
                ui.put(
                    logo_rect,
                    egui::Image::new(egui::include_image!(
                        "../../../../assets/svg/branding/openhands-logo.svg"
                    ))
                    .fit_to_exact_size(egui::vec2(22.0, 22.0)),
                );
            }
        } else {
            let logo_rect = egui::Rect::from_min_size(
                header.left_top() + egui::vec2(18.0, 14.0),
                egui::vec2(22.0, 22.0),
            );
            ui.put(
                logo_rect,
                egui::Image::new(egui::include_image!(
                    "../../../../assets/svg/branding/openhands-logo.svg"
                ))
                .fit_to_exact_size(egui::vec2(22.0, 22.0)),
            );
            ui.painter().text(
                egui::pos2(rect.left() + 48.0, header.center().y + 1.0),
                egui::Align2::LEFT_CENTER,
                "MashFlow",
                theme::semibold(13.5),
                TEXT,
            );

            if hovered {
                let btn_size = egui::vec2(24.0, 24.0);
                let cy = header.center().y;
                let toggle_rect =
                    egui::Rect::from_center_size(egui::pos2(header.right() - 22.0, cy), btn_size);
                let toggle_resp = ui
                    .interact(toggle_rect, egui::Id::new("collapse-sidebar"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr("Toggle sidebar", "Réduire la barre latérale"));
                if toggle_resp.hovered() {
                    ui.painter().rect_filled(toggle_rect, 6.0, SURFACE_RAISED);
                }
                theme::sidebar_toggle(
                    ui.painter(),
                    egui::Rect::from_center_size(toggle_rect.center(), egui::vec2(15.0, 13.0)),
                    if toggle_resp.hovered() { TEXT } else { MUTED },
                );
                if toggle_resp.clicked() {
                    self.prefs.collapsed = true;
                    self.save_prefs();
                }
            }
        }
        y += 52.0;

        // "+ Nouveau chat" bordered button + 3 minimal navigation rows
        let nav_h = if collapsed { NAV_ROW_H * 4.0 } else { 44.0 + 34.0 * 3.0 + 8.0 };
        let nav_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), y),
            egui::vec2(width, nav_h),
        );
        let mut nav_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(nav_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );

        let is_home = matches!(self.screen, Screen::Home);
        if collapsed {
            if self.nav_row(
                &mut nav_ui,
                "new-chat",
                true,
                is_home,
                self.tr("New chat", "Nouveau chat"),
                |p, r| theme::plus(p, r, MUTED, 12.0),
            ) {
                self.navigate_to(Screen::Home);
                self.popup = None;
            }
        } else {
            let btn_outer = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 14.0, y),
                egui::vec2(width - 28.0, 34.0),
            );
            let (_, _) = nav_ui.allocate_exact_size(egui::vec2(width, 42.0), egui::Sense::hover());
            let click_resp = nav_ui
                .interact(btn_outer, egui::Id::new("new-conv-btn"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let btn_fill = if click_resp.hovered() {
                SURFACE_RAISED
            } else if is_home {
                egui::Color32::from_rgb(0x1F, 0x1F, 0x1D)
            } else {
                egui::Color32::from_rgb(0x18, 0x18, 0x16)
            };
            nav_ui.painter().rect_filled(btn_outer, 8.0, btn_fill);
            nav_ui.painter().rect_stroke(
                btn_outer,
                8.0,
                egui::Stroke::new(1.0, BORDER),
                egui::StrokeKind::Inside,
            );
            let plus_rect = egui::Rect::from_center_size(
                egui::pos2(btn_outer.left() + 18.0, btn_outer.center().y),
                egui::vec2(10.0, 10.0),
            );
            theme::plus(nav_ui.painter(), plus_rect, TEXT, 9.0);
            nav_ui.painter().text(
                egui::pos2(btn_outer.left() + 30.0, btn_outer.center().y),
                egui::Align2::LEFT_CENTER,
                self.tr("New chat", "Nouveau chat"),
                theme::semibold(12.5),
                TEXT,
            );
            if click_resp.clicked() {
                self.navigate_to(Screen::Home);
                self.popup = None;
            }
            nav_ui.add_space(4.0);
        }

        let nav_items = [
            (
                "history",
                matches!(self.screen, Screen::History),
                self.tr("Projects & history", "Projets & historique"),
                Screen::History,
            ),
            (
                "automate",
                matches!(self.screen, Screen::Automations),
                self.tr("Automations", "Automatisations"),
                Screen::Automations,
            ),
            (
                "customize",
                matches!(self.screen, Screen::Customize),
                self.tr("Extensions", "Extensions"),
                Screen::Customize,
            ),
        ];

        for (id, active, label, target_screen) in nav_items {
            if collapsed {
                if self.nav_row(&mut nav_ui, id, true, active, label, |p, r| {
                    ui.painter()
                        .circle_filled(r.center(), 3.0, if active { TEXT } else { MUTED });
                    let _ = p;
                }) {
                    if matches!(target_screen, Screen::Automations) {
                        self.refresh_automations();
                    }
                    self.navigate_to(target_screen);
                }
            } else {
                let row_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 14.0, nav_ui.cursor().top()),
                    egui::vec2(width - 28.0, 30.0),
                );
                let (_, resp) = nav_ui.allocate_exact_size(
                    egui::vec2(width, 34.0),
                    egui::Sense::click(),
                );
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if active {
                    nav_ui.painter().rect_filled(row_rect, 6.0, SURFACE);
                } else if resp.hovered() {
                    nav_ui
                        .painter()
                        .rect_filled(row_rect, 6.0, egui::Color32::from_rgb(0x18, 0x18, 0x16));
                }
                nav_ui.painter().text(
                    egui::pos2(rect.left() + 26.0, row_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &label,
                    if active {
                        theme::semibold(12.5)
                    } else {
                        egui::FontId::proportional(12.5)
                    },
                    if active || resp.hovered() {
                        TEXT
                    } else {
                        MUTED
                    },
                );
                if resp.clicked() {
                    if matches!(target_screen, Screen::Automations) {
                        self.refresh_automations();
                    }
                    self.navigate_to(target_screen);
                }
            }
        }
        y += nav_h + 12.0;

        if collapsed {
            self.draw_footer(
                ui,
                egui::Rect::from_min_size(
                    egui::pos2(rect.left(), rect.bottom() - 48.0),
                    egui::vec2(width, 48.0),
                ),
                true,
            );
            return;
        }

        let footer_h = 46.0;
        let list_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), y),
            egui::vec2(width, (rect.bottom() - footer_h - y).max(0.0)),
        );
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.draw_conversation_panel(&mut list_ui);

        self.draw_footer(
            ui,
            egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.bottom() - footer_h),
                egui::vec2(width, footer_h),
            ),
            false,
        );
    }

    pub(super) fn draw_onboarding_card(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        ui.painter().rect_filled(rect, 0.0, BASE);
        ui.painter()
            .hline(rect.x_range(), rect.top(), egui::Stroke::new(1.0, BORDER));
        let card = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 8.0, rect.top() + 6.0),
            egui::vec2(rect.width() - 16.0, 36.0),
        );
        let response = ui.interact(card, egui::Id::new("onboarding-card"), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            card,
            8.0,
            if response.hovered() {
                SURFACE_RAISED
            } else {
                SURFACE
            },
        );
        let mut completed = 0;
        if !matches!(self.backend, Backend::Connecting) {
            completed += 1;
        }
        if self.llm.api_key().is_some() {
            completed += 1;
        }
        if !self.conversations.is_empty() {
            completed += 1;
        }
        if !self.workspaces.is_empty() || self.selected_workspace.is_some() {
            completed += 1;
        }
        ui.painter().text(
            egui::pos2(card.left() + 12.0, card.center().y),
            egui::Align2::LEFT_CENTER,
            self.tr("Getting started", "Premiers pas"),
            egui::FontId::proportional(12.5),
            TEXT_SOFT,
        );
        let progress = format!("{completed}/4");
        let progress_galley =
            ui.painter()
                .layout_no_wrap(progress, egui::FontId::proportional(10.5), MUTED);
        ui.painter().galley(
            egui::pos2(
                card.right() - progress_galley.size().x - 24.0,
                card.center().y - progress_galley.size().y / 2.0,
            ),
            progress_galley,
            MUTED,
        );
        theme::chevron(
            ui.painter(),
            egui::pos2(card.right() - 12.0, card.center().y),
            8.0,
            MUTED,
            if self.onboarding_open {
                theme::Chevron::Down
            } else {
                theme::Chevron::Right
            },
        );
        if response.clicked() {
            self.onboarding_open = !self.onboarding_open;
        }
    }

    pub(super) fn draw_onboarding_dialog(&mut self, ctx: &egui::Context) {
        if !self.onboarding_open {
            return;
        }
        let steps = [
            (
                !matches!(self.backend, Backend::Connecting),
                self.tr("Local data ready", "Données locales prêtes"),
            ),
            (
                self.llm.api_key().is_some(),
                self.tr("Configure an LLM", "Configurer un LLM"),
            ),
            (
                !self.conversations.is_empty(),
                self.tr("Start a conversation", "Démarrer une conversation"),
            ),
            (
                !self.workspaces.is_empty() || self.selected_workspace.is_some(),
                self.tr("Choose a project folder", "Choisir un dossier de projet"),
            ),
        ];
        let mut close = false;
        egui::Window::new(self.tr("Getting started", "Premiers pas"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size([300.0, 206.0])
            .anchor(egui::Align2::LEFT_BOTTOM, [16.0, -52.0])
            .frame(
                egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(self.tr("Getting started", "Premiers pas"))
                        .font(theme::semibold(16.0))
                        .color(TEXT),
                );
                ui.add_space(10.0);
                for (done, label) in steps {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(18.0, 22.0), egui::Sense::hover());
                        if done {
                            theme::check(ui.painter(), rect.center(), 12.0, GREEN);
                        } else {
                            ui.painter().circle_stroke(
                                rect.center(),
                                4.0,
                                egui::Stroke::new(1.0, BORDER_STRONG),
                            );
                        }
                        ui.label(egui::RichText::new(label).size(13.0).color(if done {
                            TEXT_SOFT
                        } else {
                            MUTED
                        }));
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(self.tr("Close", "Fermer")).clicked() {
                        close = true;
                    }
                    if ui.button(self.tr("Hide card", "Masquer la carte")).clicked() {
                        self.prefs.show_onboarding = false;
                        self.save_prefs();
                        close = true;
                    }
                });
            });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.onboarding_open = false;
        }
    }

    pub(super) fn nav_row(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        collapsed: bool,
        active: bool,
        label: String,
        icon: impl FnOnce(&egui::Painter, egui::Rect),
    ) -> bool {
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(ui.cursor().left() + 6.0, ui.cursor().top()),
            egui::vec2(ui.available_width() - 12.0, NAV_ROW_H),
        );
        let (_, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), NAV_ROW_H),
            egui::Sense::click(),
        );
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() || active {
            ui.painter().rect_filled(row_rect, 6.0, SURFACE_RAISED);
        }
        let color = if active || response.hovered() {
            TEXT
        } else {
            TEXT_SOFT
        };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(
                if collapsed {
                    row_rect.center().x
                } else {
                    row_rect.left() + 14.0
                },
                row_rect.center().y,
            ),
            egui::vec2(18.0, 18.0),
        );
        icon(ui.painter(), icon_rect);
        if !collapsed {
            let text_pos = egui::pos2(row_rect.left() + 30.0, row_rect.center().y);
            ui.painter().with_clip_rect(row_rect).text(
                text_pos,
                egui::Align2::LEFT_CENTER,
                &label,
                egui::FontId::proportional(13.0),
                color,
            );
        }
        if response.clicked() {
            let _ = id;
            return true;
        }
        if collapsed {
            response.on_hover_text(label);
        }
        false
    }

    pub(super) fn open_command_menu(&mut self) {
        self.command_menu_open = true;
        self.command_query.clear();
        self.command_focus = true;
    }

    pub(super) fn draw_conversation_panel(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let list_height = (ui.available_height() - 4.0).max(0.0);
        let list_rect = egui::Rect::from_min_size(
            egui::pos2(ui.cursor().left(), ui.cursor().top()),
            egui::vec2(width, list_height),
        );
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("conversation-list")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                if self.dragging_conversation_id.is_some() {
                    if let Some(pos) = ui.ctx().input(|i| i.pointer.latest_pos()) {
                        let edge_zone = 48.0;
                        if pos.x >= list_rect.left() - 40.0 && pos.x <= list_rect.right() + 80.0 {
                            if pos.y < list_rect.top() + edge_zone && pos.y >= list_rect.top() - 120.0 {
                                let delta = ((list_rect.top() + edge_zone - pos.y).clamp(2.0, 64.0)) * 0.45;
                                ui.scroll_with_delta(egui::vec2(0.0, delta));
                                ui.ctx().request_repaint();
                            } else if pos.y > list_rect.bottom() - edge_zone
                                && pos.y <= list_rect.bottom() + 120.0
                            {
                                let delta = ((pos.y - (list_rect.bottom() - edge_zone)).clamp(2.0, 64.0)) * 0.45;
                                ui.scroll_with_delta(egui::vec2(0.0, -delta));
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                }
                let inner_w = ui.available_width().min(width);
                self.draw_list(ui, inner_w, list_rect);
            });
    }

    pub(super) fn draw_list(&mut self, ui: &mut egui::Ui, width: f32, _list_rect: egui::Rect) {
        if self.loading && self.conversations.is_empty() {
            for _ in 0..4 {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width - 24.0, 28.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6.0, SURFACE);
            }
            return;
        }

        self.drag_hovered_project = None;

        // Section Header: "Récents" (matches Design Board 01/02/03/04)
        let (header_rect, _) =
            ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
        ui.painter().text(
            egui::pos2(header_rect.left() + 22.0, header_rect.center().y),
            egui::Align2::LEFT_CENTER,
            self.tr("Recents", "Récents"),
            theme::semibold(11.0),
            DIM,
        );
        ui.add_space(2.0);

        let pinned = self.pinned();
        for conversation in &pinned {
            self.draw_card(ui, width, conversation, false);
        }

        let recent = self.conversations_by_recent();
        let unpinned: Vec<Conversation> = recent
            .into_iter()
            .filter(|c| !pinned.iter().any(|p| p.id == c.id))
            .collect();

        if pinned.is_empty() && unpinned.is_empty() {
            let (empty_r, _) =
                ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::hover());
            ui.painter().text(
                egui::pos2(empty_r.left() + 22.0, empty_r.center().y),
                egui::Align2::LEFT_CENTER,
                self.tr("No recent chats", "Aucune conversation"),
                egui::FontId::proportional(12.0),
                DIM,
            );
        } else {
            for conversation in unpinned {
                self.draw_card(ui, width, &conversation, false);
            }
        }
    }

    pub(super) fn draw_section_title(&mut self, ui: &mut egui::Ui, title: &str, pin: bool) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width() - 12.0, 26.0),
            egui::Sense::hover(),
        );
        if pin {
            theme::pin(
                ui.painter(),
                egui::pos2(rect.left() + 16.0, rect.center().y),
                11.0,
                MUTED,
            );
            ui.painter().text(
                egui::pos2(rect.left() + 26.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(12.0),
                MUTED,
            );
        }
    }

    pub(super) fn draw_empty(&mut self, ui: &mut egui::Ui) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), egui::Sense::hover());
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            self.t("CONVERSATION$NO_CONVERSATIONS"),
            egui::FontId::proportional(12.0),
            MUTED,
        );
    }

    pub(super) fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        conversation: &Conversation,
        indented: bool,
    ) {
        let left_pad = if indented { 22.0 } else { 12.0 };
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(ui.cursor().left() + left_pad, ui.cursor().top()),
            egui::vec2((width - left_pad - 12.0).max(40.0), 28.0),
        );
        let (_, response) =
            ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let active = matches!(&self.screen, Screen::Conversation(id) if id == &conversation.id);
        let is_being_dragged =
            self.dragging_conversation_id.as_deref() == Some(conversation.id.as_str());
        let hovered = (ui.rect_contains_pointer(row_rect) || response.hovered())
            && self.dragging_conversation_id.is_none();
        if is_being_dragged {
            ui.painter()
                .rect_filled(row_rect, 6.0, GOLD.gamma_multiply(0.14));
            ui.painter().rect_stroke(
                row_rect,
                6.0,
                egui::Stroke::new(1.0, GOLD.gamma_multiply(0.75)),
                egui::StrokeKind::Inside,
            );
        } else if active {
            ui.painter().rect_filled(row_rect, 6.0, SURFACE);
        } else if hovered {
            ui.painter().rect_filled(
                row_rect,
                6.0,
                egui::Color32::from_rgb(0x18, 0x18, 0x16),
            );
        }
        let is_running = self.engines.contains_key(&conversation.id)
            || conversation.execution_status.as_deref() == Some("running");
        if is_running {
            draw_status_dot(
                ui.painter(),
                egui::pos2(row_rect.left() + 8.0, row_rect.center().y),
                DotStatus::Working,
                conversation.sandbox_status.as_deref(),
            );
        }
        let text_left = if is_running {
            row_rect.left() + 18.0
        } else {
            row_rect.left() + 10.0
        };
        let title_color = if conversation.is_archived_status() {
            DIM
        } else if active || hovered {
            TEXT
        } else {
            MUTED
        };
        let title_rect = egui::Rect::from_min_max(
            egui::pos2(text_left, row_rect.top() + 3.0),
            egui::pos2(
                if hovered {
                    row_rect.right() - 48.0
                } else {
                    row_rect.right() - 8.0
                },
                row_rect.bottom() - 3.0,
            ),
        );
        let clean_title = crate::model::clean_display_title(&conversation.title);
        self.draw_truncated(ui, title_rect, &clean_title, 12.5, title_color);

        let mut pin_clicked = false;
        let mut menu_clicked = false;
        let mut over_action_btn = false;
        if hovered {
            let pin_rect = egui::Rect::from_center_size(
                egui::pos2(row_rect.right() - 36.0, row_rect.center().y),
                egui::vec2(20.0, 20.0),
            );
            let pin_resp = ui.interact(
                pin_rect,
                egui::Id::new(("pin", &conversation.id)),
                egui::Sense::click(),
            );
            if pin_resp.hovered() {
                over_action_btn = true;
                ui.painter()
                    .rect_filled(pin_rect, 4.0, egui::Color32::from_white_alpha(18));
            }
            let pinned = self.prefs.pinned.iter().any(|p| p == &conversation.id);
            theme::pin(
                ui.painter(),
                pin_rect.center(),
                10.5,
                if pinned { GOLD } else { MUTED },
            );
            pin_clicked = pin_resp.clicked();
            pin_resp.on_hover_text(if pinned {
                self.tr("Remove from favorites", "Retirer des favoris")
            } else {
                self.tr("Add to favorites", "Favori")
            });

            let menu_rect = egui::Rect::from_center_size(
                egui::pos2(row_rect.right() - 14.0, row_rect.center().y),
                egui::vec2(20.0, 20.0),
            );
            let menu_resp = ui.interact(
                menu_rect,
                egui::Id::new(("menu", &conversation.id)),
                egui::Sense::click(),
            );
            if menu_resp.hovered() {
                over_action_btn = true;
                ui.painter()
                    .rect_filled(menu_rect, 4.0, egui::Color32::from_white_alpha(18));
            }
            theme::more(
                ui.painter(),
                menu_rect.center(),
                if menu_resp.hovered() { TEXT } else { MUTED },
            );
            menu_clicked = menu_resp.clicked();
            menu_resp.on_hover_text(self.t("COMMON$MORE_OPTIONS"));
        }

        if !over_action_btn
            && self.dragging_conversation_id.is_none()
            && (response.drag_started() || response.dragged())
        {
            let moved_enough = ui.ctx().input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.latest_pos())
                    .map(|(a, b)| a.distance(b) > 5.0)
                    .unwrap_or(false)
            });
            if moved_enough {
                self.dragging_conversation_id = Some(conversation.id.clone());
                self.popup = None;
            }
        }

        if pin_clicked {
            self.toggle_pin(conversation.id.clone());
        } else if menu_clicked || response.secondary_clicked() {
            let anchor_pos = ui
                .ctx()
                .input(|i| i.pointer.interact_pos())
                .unwrap_or_else(|| egui::pos2(row_rect.right() - 180.0, row_rect.bottom() + 2.0));
            self.popup = Some(Popup::Context {
                id: conversation.id.clone(),
                pos: anchor_pos,
            });
            self.popup_just_opened = true;
        } else if response.clicked() && self.dragging_conversation_id.is_none() {
            self.show_conversation(conversation.id.clone());
            self.popup = None;
        }
    }

    pub(super) fn draw_truncated(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        text: &str,
        size: f32,
        color: egui::Color32,
    ) {
        let font = egui::FontId::proportional(size);
        let galley = truncate_text_to_px(ui.painter(), text, font, color, rect.width());
        ui.painter().with_clip_rect(rect).galley(
            egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }

    pub(super) fn draw_footer(&mut self, ui: &mut egui::Ui, rect: egui::Rect, collapsed: bool) {
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(0x10, 0x10, 0x0F));
        ui.painter().hline(
            (rect.left() + 14.0)..=(rect.right() - 14.0),
            rect.top(),
            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x1E, 0x1E, 0x1C)),
        );
        let is_settings = matches!(self.screen, Screen::Settings);
        if collapsed {
            let gear_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(36.0, 32.0));
            let gear_resp = ui
                .interact(
                    gear_rect,
                    egui::Id::new("settings-collapsed"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.t("SIDEBAR$SETTINGS"));
            if gear_resp.hovered() || is_settings {
                ui.painter().rect_filled(gear_rect, 6.0, SURFACE);
            }
            theme::gear(
                ui.painter(),
                gear_rect.center(),
                9.0,
                if gear_resp.hovered() || is_settings {
                    TEXT
                } else {
                    MUTED
                },
            );
            if gear_resp.clicked() {
                self.open_settings();
            }
            return;
        }

        let row_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 12.0, rect.top() + 8.0),
            egui::vec2(rect.width() - 24.0, 28.0),
        );
        let resp = ui
            .interact(row_rect, egui::Id::new("sidebar-settings-row"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if is_settings {
            ui.painter().rect_filled(row_rect, 6.0, SURFACE);
        } else if resp.hovered() {
            ui.painter().rect_filled(
                row_rect,
                6.0,
                egui::Color32::from_rgb(0x18, 0x18, 0x16),
            );
        }
        ui.painter().text(
            egui::pos2(row_rect.left() + 10.0, row_rect.center().y),
            egui::Align2::LEFT_CENTER,
            self.tr("Settings", "Paramètres"),
            if is_settings {
                theme::semibold(12.5)
            } else {
                egui::FontId::proportional(12.5)
            },
            if resp.hovered() || is_settings {
                TEXT
            } else {
                MUTED
            },
        );
        ui.painter().text(
            egui::pos2(row_rect.right() - 10.0, row_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "v1.0.8",
            egui::FontId::monospace(11.0),
            DIM,
        );
        if resp.clicked() {
            self.open_settings();
        }
    }

    /// Settings ▸ GitHub — the "GitHub Apps" plugin page.
    ///
    /// Lets the user paste a personal access token (fine-grained `github_pat_…` or classic
    /// `ghp_…`), verify it against the API, pick a repository from the ones the token can
    /// reach, register a local clone, then pull/publish from the UI.
    pub(super) fn draw_github_settings(&mut self, ui: &mut egui::Ui, max_w: f32) {
        ui.label(
            egui::RichText::new(self.tr("GitHub Access", "Accès GitHub"))
                .font(theme::semibold(20.0))
                .color(TEXT),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.tr(
                "Connect a repository so the agent can read, update and publish your code from the cloud.",
                "Connectez un dépôt pour que l'agent puisse lire, mettre à jour et publier votre code depuis le cloud.",
            ))
            .size(13.0)
            .color(MUTED),
        );
        ui.add_space(18.0);

        // ── 1. Token + activation ────────────────────────────────────────────────
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(10.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_width(max_w - 38.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(self.tr("Personal access token", "Jeton d'accès personnel"))
                            .font(theme::semibold(14.0))
                            .color(TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::toggle_switch(ui, &mut self.github.enabled) {
                            let snapshot = self.github.clone();
                            if let Err(err) = crate::github::save_settings(&snapshot) {
                                self.toast(err, true);
                            }
                        }
                        ui.label(
                            egui::RichText::new(if self.github.enabled {
                                self.tr("Plugin enabled", "Plugin activé")
                            } else {
                                self.tr("Plugin disabled", "Plugin désactivé")
                            })
                            .size(11.5)
                            .color(if self.github.enabled { GOLD } else { MUTED }),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "To see both PUBLIC and PRIVATE repositories, use a Classic Token with the 'repo' scope (pre-selected below), or a Fine-Grained Token with 'All repositories' + 'Contents: Read & write'.",
                        "Pour afficher vos dépôts PUBLICS et PRIVÉS, utilisez un jeton classique avec la permission 'repo' (pré-cochée via le lien ci-dessous), ou un jeton fine-grained configuré sur « All repositories » + « Contents : Read & write ».",
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
                ui.add_space(4.0);
                if ui
                    .link(
                        egui::RichText::new(self.tr(
                            "↗ Generate a GitHub token with Private Repos pre-checked (scope: repo)",
                            "↗ Générer un token GitHub avec Dépôts Privés pré-cochés (scope : repo)",
                        ))
                        .size(11.5)
                        .color(GOLD),
                    )
                    .clicked()
                {
                    self.ctx.open_url(egui::OpenUrl::new_tab(
                        "https://github.com/settings/tokens/new?scopes=repo&description=MashFlow-Private-Repos",
                    ));
                }
                ui.add_space(10.0);

                if !self.github.login.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("● {}", self.github.login))
                                .font(theme::semibold(12.5))
                                .color(GREEN),
                        );
                        ui.label(
                            egui::RichText::new(self.tr("connected", "connecté"))
                                .size(11.5)
                                .color(MUTED),
                        );
                    });
                    ui.add_space(8.0);
                }

                ui.horizontal(|ui| {
                    let hint = self.tr("github_pat_… or ghp_…", "github_pat_… ou ghp_…");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.github_token_input)
                            .password(true)
                            .desired_width(360.0)
                            .hint_text(hint),
                    );
                    let can_act = !self.github_busy && !self.github_token_input.trim().is_empty();
                    if ui
                        .add_enabled(can_act, egui::Button::new(self.tr("Verify", "Vérifier")))
                        .clicked()
                    {
                        let token = self.github_token_input.trim().to_string();
                        if let Err(err) = crate::github::validate_token(&token) {
                            self.toast(err, true);
                        } else {
                            self.github_busy = true;
                            let tx = self.tx.clone();
                            let ctx = self.ctx.clone();
                            std::thread::spawn(move || {
                                let result = crate::github::verify_token(&token)
                                    .map(|id| (id.login, id.name));
                                deliver(&tx, &ctx, Msg::GitHubVerified(result));
                            });
                        }
                    }
                    if self.github_busy {
                        ui.add(egui::Spinner::new().size(14.0).color(GOLD));
                    }
                });
                ui.add_space(10.0);

                let org_cb_label = self.tr(
                    "Include a GitHub Organization (2nd API key)",
                    "Inclure une Organisation GitHub (2e clé API)",
                );
                if ui
                    .checkbox(
                        &mut self.github.org_enabled,
                        egui::RichText::new(org_cb_label)
                            .font(theme::semibold(12.0))
                            .color(TEXT),
                    )
                    .changed()
                {
                    let _ = crate::github::save_settings(&self.github);
                }

                if self.github.org_enabled {
                    ui.add_space(4.0);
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
                        self.ctx.open_url(egui::OpenUrl::new_tab(
                            "https://github.com/settings/personal-access-tokens/new",
                        ));
                    }
                    ui.add_space(4.0);
                    let org_hint = self.tr(
                        "Organization API key (github_pat_… / ghp_…)",
                        "Clé API de l'Organisation (github_pat_… / ghp_…)",
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.github_org_token_input)
                            .password(true)
                            .desired_width(360.0)
                            .hint_text(org_hint),
                    );
                    ui.add_space(8.0);
                }

                ui.horizontal(|ui| {
                    let save_label = self.tr("Save token(s)", "Enregistrer la/les clé(s)");
                    let has_any_input = !self.github_token_input.trim().is_empty()
                        || (self.github.org_enabled && !self.github_org_token_input.trim().is_empty());
                    if ui
                        .add_enabled(has_any_input, egui::Button::new(save_label))
                        .clicked()
                    {
                        let token = self.github_token_input.trim().to_string();
                        let org_token = self.github_org_token_input.trim().to_string();
                        let check_res = if !token.is_empty() {
                            crate::github::validate_token(&token)
                        } else {
                            crate::github::validate_token(&org_token)
                        };
                        match check_res {
                            Err(err) => self.toast(err, true),
                            Ok(()) => {
                                if !token.is_empty() {
                                    self.github.token = token.clone();
                                    self.github_token_input.clear();
                                }
                                if self.github.org_enabled && !org_token.is_empty() {
                                    self.github.org_token = org_token.clone();
                                    self.github_org_token_input.clear();
                                }
                                self.github.enabled = true;
                                match crate::github::save_settings(&self.github) {
                                    Ok(()) => {
                                        self.github_busy = true;
                                        let verify_tok = if !token.is_empty() {
                                            token
                                        } else if !org_token.is_empty() {
                                            org_token
                                        } else {
                                            self.github.token.clone()
                                        };
                                        let tx = self.tx.clone();
                                        let ctx = self.ctx.clone();
                                        std::thread::spawn(move || {
                                            let result = crate::github::verify_token(&verify_tok)
                                                .map(|id| (id.login, id.name));
                                            deliver(&tx, &ctx, Msg::GitHubVerified(result));
                                        });
                                    }
                                    Err(err) => self.toast(err, true),
                                }
                            }
                        }
                    }
                    if crate::github::is_configured(&self.github)
                        && ui
                            .button(self.tr("Remove token", "Supprimer le jeton"))
                            .clicked()
                    {
                        self.github.token.clear();
                        self.github.org_token.clear();
                        self.github.login.clear();
                        self.github_remotes.clear();
                        self.github_repos_fetched_once = false;
                        match crate::github::save_settings(&self.github) {
                            Ok(()) => {
                                self.toast(self.tr("GitHub token removed.", "Jeton GitHub supprimé."), false)
                            }
                            Err(err) => self.toast(err, true),
                        }
                    }
                    if crate::github::is_configured(&self.github)
                        && ui
                            .add_enabled(
                                !self.github_busy,
                                egui::Button::new(self.tr(
                                    "Load my repositories",
                                    "Charger mes dépôts",
                                )),
                            )
                            .clicked()
                    {
                        self.github_busy = true;
                        let settings = self.github.clone();
                        let tx = self.tx.clone();
                        let ctx = self.ctx.clone();
                        std::thread::spawn(move || {
                            let result = crate::github::list_all_repos(&settings);
                            deliver(&tx, &ctx, Msg::GitHubRepos(result));
                        });
                    }
                });
            });

        ui.add_space(16.0);

        // ── 2. Registered repositories ───────────────────────────────────────────
        let mut to_remove: Option<String> = None;
        let mut action: Option<(String, &'static str)> = None;
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(10.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_width(max_w - 38.0);
                ui.label(
                    egui::RichText::new(self.tr("Repositories", "Dépôts"))
                        .font(theme::semibold(14.0))
                        .color(TEXT),
                );
                ui.add_space(10.0);
                if self.github.repos.is_empty() {
                    ui.label(
                        egui::RichText::new(self.tr(
                            "No repository registered yet. Add one below.",
                            "Aucun dépôt enregistré. Ajoutez-en un ci-dessous.",
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                } else {
                    let names: Vec<String> =
                        self.github.repos.iter().map(|r| r.id.clone()).collect();
                    for id in names {
                        let Some(index) = self.github.repos.iter().position(|r| r.id == id) else {
                            continue;
                        };
                        egui::Frame::NONE
                            .fill(BASE)
                            .stroke(egui::Stroke::new(1.0, BORDER))
                            .corner_radius(8.0)
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.set_width(max_w - 62.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&self.github.repos[index].full_name)
                                            .font(theme::semibold(13.0))
                                            .color(TEXT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(self.tr("Remove", "Retirer"))
                                                .clicked()
                                            {
                                                to_remove =
                                                    Some(self.github.repos[index].id.clone());
                                            }
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(&self.github.repos[index].local_path)
                                        .size(11.0)
                                        .monospace()
                                        .color(MUTED),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let rid = self.github.repos[index].id.clone();
                                    if ui
                                        .add_enabled(
                                            !self.github_busy
                                                && crate::github::is_configured(&self.github),
                                            egui::Button::new(self.tr("Pull", "Récupérer")),
                                        )
                                        .on_hover_text(self.tr(
                                            "Download the latest code from GitHub",
                                            "Télécharger le dernier code depuis GitHub",
                                        ))
                                        .clicked()
                                    {
                                        action = Some((rid.clone(), "pull"));
                                    }
                                    if ui
                                        .add_enabled(
                                            !self.github_busy
                                                && crate::github::is_configured(&self.github),
                                            egui::Button::new(self.tr("Publish", "Publier")),
                                        )
                                        .on_hover_text(self.tr(
                                            "Commit local changes and push them to GitHub",
                                            "Committer les changements locaux et les pousser sur GitHub",
                                        ))
                                        .clicked()
                                    {
                                        action = Some((rid.clone(), "publish"));
                                    }
                                    let mut auto = self.github.repos[index].auto_push;
                                    if Self::toggle_switch(ui, &mut auto) {
                                        self.github.repos[index].auto_push = auto;
                                        let snapshot = self.github.clone();
                                        let _ = crate::github::save_settings(&snapshot);
                                    }
                                    ui.label(
                                        egui::RichText::new(self.tr(
                                            "let the agent publish",
                                            "laisser l'agent publier",
                                        ))
                                        .size(11.0)
                                        .color(MUTED),
                                    );
                                });
                            });
                        ui.add_space(8.0);
                    }
                }
            });

        ui.add_space(16.0);

        // ── 3. Register a repository ─────────────────────────────────────────────
        egui::Frame::NONE
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(10.0)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.set_width(max_w - 38.0);
                ui.label(
                    egui::RichText::new(self.tr("Add a repository", "Ajouter un dépôt"))
                        .font(theme::semibold(14.0))
                        .color(TEXT),
                );
                ui.add_space(10.0);

                ui.label(
                    egui::RichText::new(self.tr("Remote repository", "Dépôt distant"))
                        .size(11.5)
                        .color(MUTED),
                );
                ui.add_space(4.0);
                if self.github_remotes.is_empty() {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.github_new_repo)
                            .desired_width(max_w - 62.0)
                            .hint_text("owner/repo or https://github.com/owner/repo"),
                    );
                } else {
                    let current = if self.github_pick_repo.is_empty() {
                        self.github_remotes
                            .first()
                            .map(|r| r.full_name.clone())
                            .unwrap_or_default()
                    } else {
                        self.github_pick_repo.clone()
                    };
                    egui::ComboBox::from_id_salt("github-repo-picker")
                        .width(max_w - 62.0)
                        .selected_text(ellipsize(&current, 48))
                        .show_ui(ui, |ui| {
                            let remotes = self.github_remotes.clone();
                            for repo in &remotes {
                                let label = if repo.is_org && repo.private {
                                    format!("🏢 🔒 {} [Org · Privé]", repo.full_name)
                                } else if repo.is_org {
                                    format!("🏢 🌐 {} [Org · Public]", repo.full_name)
                                } else if repo.private {
                                    format!("🔒 {} [Privé]", repo.full_name)
                                } else {
                                    format!("🌐 {} [Public]", repo.full_name)
                                };
                                ui.selectable_value(
                                    &mut self.github_pick_repo,
                                    repo.full_name.clone(),
                                    label,
                                );
                            }
                        });
                }
                ui.add_space(10.0);

                ui.label(
                    egui::RichText::new(self.tr("Local folder (clone)", "Dossier local (clone)"))
                        .size(11.5)
                        .color(MUTED),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.github_local_path)
                            .desired_width((max_w - 190.0).max(160.0))
                            .hint_text("C:\\Users\\me\\projects\\my-repo"),
                    );
                    if ui.button(self.tr("Browse…", "Parcourir…")).clicked() {
                        // A native dialog started inside `update()` deadlocks the winit loop,
                        // so the picker runs on its own thread and is collected later.
                        self.open_folder_picker(&self.ctx.clone(), false);
                    }
                });
                ui.add_space(12.0);

                let remote = if self.github_remotes.is_empty() {
                    self.github_new_repo.trim().to_string()
                } else if self.github_pick_repo.trim().is_empty() {
                    self.github_remotes
                        .first()
                        .map(|r| r.full_name.clone())
                        .unwrap_or_default()
                } else {
                    self.github_pick_repo.trim().to_string()
                };
                let ready = !remote.is_empty() && !self.github_local_path.trim().is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(self.tr("Register", "Enregistrer")))
                    .clicked()
                {
                    match crate::github::parse_repo_url(&remote) {
                        Err(err) => self.toast(err, true),
                        Ok(full_name) => {
                            let local = self.github_local_path.trim().to_string();
                            if !std::path::Path::new(&local).is_dir() {
                                self.toast(
                                    self.tr(
                                        "That local folder does not exist.",
                                        "Ce dossier local n'existe pas.",
                                    ),
                                    true,
                                );
                            } else if self
                                .github
                                .repos
                                .iter()
                                .any(|r| r.full_name.eq_ignore_ascii_case(&full_name))
                            {
                                self.toast(
                                    self.tr(
                                        "This repository is already registered.",
                                        "Ce dépôt est déjà enregistré.",
                                    ),
                                    true,
                                );
                            } else {
                                let default_branch = self
                                    .github_remotes
                                    .iter()
                                    .find(|r| r.full_name.eq_ignore_ascii_case(&full_name))
                                    .map(|r| r.default_branch.clone())
                                    .unwrap_or_else(|| "main".to_string());
                                self.github.repos.push(crate::github::RepoConfig {
                                    id: full_name.clone(),
                                    full_name: full_name.clone(),
                                    local_path: local,
                                    default_branch: default_branch.clone(),
                                    branch: default_branch,
                                    auto_push: false,
                                    author_name: String::new(),
                                    author_email: String::new(),
                                });
                                match crate::github::save_settings(&self.github) {
                                    Ok(()) => {
                                        self.github_new_repo.clear();
                                        self.github_local_path.clear();
                                        self.toast(
                                            self.tr(
                                                &format!("Repository {full_name} registered."),
                                                &format!("Dépôt {full_name} enregistré."),
                                            ),
                                            false,
                                        );
                                    }
                                    Err(err) => self.toast(err, true),
                                }
                            }
                        }
                    }
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(self.tr(
                        "The agent can also use these tools itself: github_status, github_diff and github_publish.",
                        "L'agent peut aussi utiliser ces outils lui-même : github_status, github_diff et github_publish.",
                    ))
                    .size(11.0)
                    .color(DIM),
                );
            });

        ui.add_space(16.0);

        // ── 4. Auto-Updater (https://github.com/MyMasha/mashflow · branch main) ──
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
                            "Auto-Updater · MyMasha/mashflow (main)",
                            "Auto-Updater · MyMasha/mashflow (branche main)",
                        ))
                        .font(theme::semibold(14.0))
                        .color(TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut auto_chk = self.updater.auto_check;
                        if Self::toggle_switch(ui, &mut auto_chk) {
                            self.updater.auto_check = auto_chk;
                            let _ = crate::updater::save_settings(&self.updater);
                        }
                        ui.label(
                            egui::RichText::new(self.tr("Auto-check", "Vérif. auto"))
                                .size(11.5)
                                .color(if self.updater.auto_check { GOLD } else { MUTED }),
                        );
                    });
                });
                ui.add_space(6.0);
                if self.updater_checking || self.updater_installing {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(13.0).color(GOLD));
                        ui.label(
                            egui::RichText::new(if self.updater_installing {
                                self.tr(
                                    "Downloading & applying update from MyMasha/mashflow@main…",
                                    "Téléchargement et installation depuis MyMasha/mashflow@main…",
                                )
                            } else {
                                self.tr(
                                    "Checking https://github.com/MyMasha/mashflow (main)…",
                                    "Vérification de https://github.com/MyMasha/mashflow (main)…",
                                )
                            })
                            .size(12.0)
                            .color(GOLD),
                        );
                    });
                } else if let Some(ref err) = self.updater_error {
                    ui.label(
                        egui::RichText::new(format!("⚠ {err}"))
                            .size(11.5)
                            .color(RED),
                    );
                } else if let Some(ref info) = self.updater_last_check {
                    ui.label(
                        egui::RichText::new(if info.update_available {
                            format!(
                                "⬆ Mise à jour disponible ({} · {}) : {}",
                                info.branch, info.short_sha, info.commit_message
                            )
                        } else {
                            format!(
                                "✓ MashFlow est à jour sur {} (commit {})",
                                info.branch, info.short_sha
                            )
                        })
                        .size(12.0)
                        .color(if info.update_available { GOLD } else { GREEN }),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let busy = self.updater_checking || self.updater_installing;
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(self.tr(
                                "↻ Check MyMasha/mashflow (main)",
                                "↻ Vérifier MyMasha/mashflow (main)",
                            )),
                        )
                        .clicked()
                    {
                        self.trigger_update_check(true);
                    }
                    if ui
                        .add_enabled(
                            !busy && self.updater_last_check.is_some(),
                            egui::Button::new(self.tr(
                                "⬆ Update from main",
                                "⬆ Mettre à jour depuis main",
                            )),
                        )
                        .clicked()
                    {
                        self.trigger_apply_update();
                    }
                });
            });

        if let Some(id) = to_remove {
            self.github.repos.retain(|r| r.id != id);
            match crate::github::save_settings(&self.github) {
                Ok(()) => self.toast(self.tr("Repository removed.", "Dépôt retiré."), false),
                Err(err) => self.toast(err, true),
            }
        }

        // Run the network/git work outside the paint pass: it must not block the UI.
        if let Some((repo_id, kind)) = action {
            let Some(repo) = self
                .github
                .repos
                .iter()
                .find(|r| r.id == repo_id)
                .cloned()
            else {
                return;
            };
            let settings = self.github.clone();
            self.github_busy = true;
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            let token = settings.token.clone();
            std::thread::spawn(move || {
                let result = if kind == "pull" {
                    crate::github::pull(&settings, &repo)
                } else {
                    crate::github::commit_and_push(&settings, &repo, "")
                }
                .map_err(|err| crate::github::redact(&err, &token));
                deliver(&tx, &ctx, Msg::GitHubAction(result));
            });
        }
    }

    pub(super) fn open_settings(&mut self) {
        self.settings_draft = self.llm.clone();
        self.settings_provider = self.llm.active.clone();
        let entry = self.settings_draft.entry_mut(&self.llm.active.clone()).clone();
        self.settings_api_key = entry.api_key;
        self.settings_model = if entry.model.is_empty() {
            self.llm.info().default_model.to_string()
        } else {
            entry.model
        };
        self.settings_base_url = entry.base_url;
        self.connection_status = None;
        self.navigate_to(Screen::Settings);
    }

}
