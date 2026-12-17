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
            let toggle = egui::Rect::from_center_size(header.center(), egui::vec2(28.0, 28.0));
            let response = ui
                .interact(toggle, egui::Id::new("expand-sidebar"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr("Expand sidebar", "Déplier la barre latérale"));
            if hovered || response.hovered() {
                if response.hovered() {
                    ui.painter().rect_filled(toggle, 6.0, SURFACE_RAISED);
                }
                theme::sidebar_toggle(
                    ui.painter(),
                    egui::Rect::from_center_size(toggle.center(), egui::vec2(16.0, 14.0)),
                    if response.hovered() { TEXT } else { MUTED },
                );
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
            if response.clicked() {
                self.prefs.collapsed = false;
                self.save_prefs();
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

            let btn_size = egui::vec2(28.0, 28.0);
            let cy = header.center().y;
            let toggle_rect =
                egui::Rect::from_center_size(egui::pos2(header.right() - 20.0, cy), btn_size);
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

        let has_update_card = self.updater_installing
            || self
                .updater_last_check
                .as_ref()
                .is_some_and(|u| u.update_available);
        let update_anim = ui
            .ctx()
            .animate_bool_responsive(egui::Id::new("sidebar-update-card-anim"), has_update_card);

        if collapsed {
            if has_update_card {
                let upd_icon_r = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 10.0, rect.bottom() - 88.0),
                    egui::vec2(width - 20.0, 34.0),
                );
                let upd_resp = ui
                    .interact(
                        upd_icon_r,
                        egui::Id::new("sidebar-update-collapsed"),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr(
                        "Click to install the available update",
                        "Cliquer pour installer la mise à jour disponible",
                    ));
                ui.painter().rect_filled(
                    upd_icon_r,
                    6.0,
                    GOLD.gamma_multiply(if upd_resp.hovered() { 0.30 } else { 0.18 }),
                );
                ui.painter().rect_stroke(
                    upd_icon_r,
                    6.0,
                    egui::Stroke::new(1.0, GOLD),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    upd_icon_r.center(),
                    egui::Align2::CENTER_CENTER,
                    if self.updater_installing { "⏳" } else { "⬆" },
                    theme::semibold(13.0),
                    GOLD,
                );
                if upd_resp.clicked() && !self.updater_installing {
                    self.trigger_apply_update();
                }
            }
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
        let update_h = if has_update_card || update_anim > 0.01 {
            72.0 * theme::ease_out_cubic(update_anim)
        } else {
            0.0
        };
        let list_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), y),
            egui::vec2(width, (rect.bottom() - footer_h - update_h - y).max(0.0)),
        );
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.draw_conversation_panel(&mut list_ui);

        if update_h > 4.0 {
            let upd_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.bottom() - footer_h - update_h),
                egui::vec2(width, update_h),
            );
            self.draw_sidebar_update_card(ui, upd_rect);
        }

        self.draw_footer(
            ui,
            egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.bottom() - footer_h),
                egui::vec2(width, footer_h),
            ),
            false,
        );
    }

    pub(super) fn draw_sidebar_update_card(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(0x10, 0x10, 0x0F));
        let card = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.top() + 4.0),
            egui::vec2((rect.width() - 20.0).max(40.0), (rect.height() - 8.0).max(24.0)),
        );
        let resp = ui
            .interact(
                card,
                egui::Id::new("sidebar-update-banner-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hov_t = ui
            .ctx()
            .animate_bool_responsive(egui::Id::new("sidebar-update-hov"), resp.hovered());

        let bg_fill = egui::Color32::from_rgb(
            (0x1E as f32 + 8.0 * hov_t) as u8,
            (0x17 as f32 + 5.0 * hov_t) as u8,
            (0x14 as f32 + 4.0 * hov_t) as u8,
        );
        let border_col = if hov_t > 0.2 {
            GOLD
        } else {
            GOLD.gamma_multiply(0.65)
        };
        ui.painter().rect_filled(card, 8.0, bg_fill);
        ui.painter().rect_stroke(
            card,
            8.0,
            egui::Stroke::new(1.0 + 0.5 * hov_t, border_col),
            egui::StrokeKind::Inside,
        );

        let remote_ver = self
            .updater_last_check
            .as_ref()
            .map(|u| u.remote_version.as_str())
            .unwrap_or(crate::updater::CURRENT_VERSION);

        if self.updater_installing {
            ui.painter().text(
                egui::pos2(card.left() + 12.0, card.top() + 18.0),
                egui::Align2::LEFT_CENTER,
                self.tr(
                    &format!("⏳ Installation de v{remote_ver}…"),
                    &format!("⏳ Installation de v{remote_ver}…"),
                ),
                theme::semibold(11.5),
                GOLD,
            );
            ui.painter().text(
                egui::pos2(card.left() + 12.0, card.bottom() - 16.0),
                egui::Align2::LEFT_CENTER,
                self.tr(
                    "Téléchargement & redémarrage auto…",
                    "Téléchargement & redémarrage auto…",
                ),
                egui::FontId::proportional(10.5),
                TEXT_SOFT,
            );
        } else {
            ui.painter().text(
                egui::pos2(card.left() + 10.0, card.top() + 16.0),
                egui::Align2::LEFT_CENTER,
                self.tr(
                    &format!("⬆ Mise à jour v{remote_ver} disponible"),
                    &format!("⬆ Mise à jour v{remote_ver} disponible"),
                ),
                theme::semibold(11.5),
                TEXT,
            );
            let btn_rect = egui::Rect::from_min_size(
                egui::pos2(card.left() + 8.0, card.bottom() - 28.0),
                egui::vec2((card.width() - 16.0).max(40.0), 22.0),
            );
            ui.painter().rect_filled(
                btn_rect,
                5.0,
                if resp.hovered() {
                    GOLD
                } else {
                    GOLD.gamma_multiply(0.85)
                },
            );
            ui.painter().text(
                btn_rect.center(),
                egui::Align2::CENTER_CENTER,
                self.tr(
                    &format!("Mettre à jour vers v{remote_ver}"),
                    &format!("Mettre à jour vers v{remote_ver}"),
                ),
                theme::semibold(11.0),
                egui::Color32::WHITE,
            );
            if resp.clicked() {
                self.trigger_apply_update();
            }
        }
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
        if draw_modal_backdrop(ctx, "onboarding-modal-backdrop") {
            close = true;
        }
        egui::Window::new(self.tr("Getting started", "Premiers pas"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .fixed_size([310.0, 218.0])
            .anchor(egui::Align2::LEFT_BOTTOM, [16.0, -52.0])
            .frame(
                egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                if Self::dialog_header(ui, &self.tr("Getting started", "Premiers pas")) {
                    close = true;
                }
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
        if close {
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

    pub(super) fn draw_list(&mut self, ui: &mut egui::Ui, width: f32, list_rect: egui::Rect) {
        if self.loading && self.conversations.is_empty() {
            for _ in 0..4 {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width - 20.0, CARD_H), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6.0, SURFACE);
            }
            return;
        }

        self.drag_hovered_project = None;
        let is_dragging = self.dragging_conversation_id.is_some();
        let pointer_pos = ui.ctx().input(|i| i.pointer.latest_pos());

        // Favorites / Pinned conversations (if any)
        let pinned = self.pinned();
        if !pinned.is_empty() {
            let fav_title = self.tr("Favorites", "Favoris");
            self.draw_section_title(ui, &fav_title, true);
            for conversation in pinned {
                self.draw_card(ui, width, &conversation, false);
            }
            ui.add_space(6.0);
        }

        // Projects Section Header ("Projets" on left, ≤5j badge + Filter + FolderPlus on right)
        let header_h = 28.0;
        let (header_rect, _) =
            ui.allocate_exact_size(egui::vec2(width, header_h), egui::Sense::hover());
        ui.painter().text(
            egui::pos2(header_rect.left() + 14.0, header_rect.center().y),
            egui::Align2::LEFT_CENTER,
            self.tr("Projects", "Projets"),
            egui::FontId::proportional(12.0),
            MUTED,
        );

        let days_badge_label = if self.prefs.sidebar_max_days == 0 {
            "∞".to_string()
        } else {
            format!("≤{}j", self.prefs.sidebar_max_days)
        };
        let badge_rect = egui::Rect::from_center_size(
            egui::pos2(header_rect.right() - 80.0, header_rect.center().y),
            egui::vec2(34.0, 20.0),
        );
        let badge_resp = ui
            .interact(
                badge_rect,
                egui::Id::new("days-filter-badge"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Auto-hide history older than N days (click to change)",
                "Masquer automatiquement l'historique plus ancien que N jours (cliquer pour modifier)",
            ));
        ui.painter().rect_filled(
            badge_rect,
            5.0,
            if badge_resp.hovered() {
                SURFACE_RAISED
            } else {
                SURFACE
            },
        );
        ui.painter().rect_stroke(
            badge_rect,
            5.0,
            egui::Stroke::new(
                1.0,
                if self.prefs.sidebar_max_days > 0 {
                    GOLD.gamma_multiply(0.55)
                } else {
                    BORDER
                },
            ),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            badge_rect.center(),
            egui::Align2::CENTER_CENTER,
            days_badge_label,
            theme::semibold(10.5),
            if self.prefs.sidebar_max_days > 0 {
                GOLD
            } else {
                MUTED
            },
        );

        let filter_rect = egui::Rect::from_center_size(
            egui::pos2(header_rect.right() - 50.0, header_rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        let filter_resp = ui
            .interact(filter_rect, egui::Id::new("filter-panel"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Sort, projects & date retention",
                "Tri, projets & rétention par date",
            ));
        if filter_resp.hovered() {
            ui.painter().rect_filled(filter_rect, 5.0, SURFACE_RAISED);
        }
        theme::filter(
            ui.painter(),
            egui::Rect::from_center_size(filter_rect.center(), egui::vec2(20.0, 20.0)),
            if filter_resp.hovered() { TEXT } else { MUTED },
        );
        if filter_resp.clicked() || badge_resp.clicked() {
            self.popup = Some(Popup::Filter(filter_resp.rect.left_bottom()));
            self.popup_just_opened = true;
        }

        let new_proj_rect = egui::Rect::from_center_size(
            egui::pos2(header_rect.right() - 18.0, header_rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        let new_proj_resp = ui
            .interact(
                new_proj_rect,
                egui::Id::new("new-project-btn"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr("Add project folder", "Ajouter un dossier de projet"));
        if new_proj_resp.hovered() {
            ui.painter().rect_filled(new_proj_rect, 5.0, SURFACE_RAISED);
        }
        theme::folder_plus(
            ui.painter(),
            egui::Rect::from_center_size(new_proj_rect.center(), egui::vec2(20.0, 20.0)),
            if new_proj_resp.hovered() { TEXT } else { MUTED },
        );
        if new_proj_resp.clicked() {
            let ctx = ui.ctx().clone();
            self.open_folder_picker(&ctx, FolderPickTarget::Workspace);
        } else if new_proj_resp.secondary_clicked() {
            self.open_project_menu(new_proj_resp.rect.left_bottom(), None);
        }

        if self.prefs.grouped {
            let all_projects = self.project_groups();
            let total_projects_count = all_projects.len();
            let active_ws_norm = self
                .selected_workspace
                .as_ref()
                .map(|w| crate::model::normalize_workspace_path(&w.path).to_lowercase());
            let max_unpinned_projects = if self.prefs.sidebar_max_projects == 0 {
                usize::MAX
            } else {
                self.prefs.sidebar_max_projects
            };
            let mut recent_unpinned_count = 0usize;
            let projects: Vec<(String, String, Vec<Conversation>, String)> = all_projects
                .into_iter()
                .filter(|(_, _, _, proj_path)| {
                    let is_pinned = self.is_project_pinned(proj_path);
                    let is_active = active_ws_norm
                        .as_deref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(proj_path));
                    if is_pinned || is_active {
                        true
                    } else if recent_unpinned_count < max_unpinned_projects {
                        recent_unpinned_count += 1;
                        true
                    } else {
                        false
                    }
                })
                .collect();
            let hidden_projects_count = total_projects_count.saturating_sub(projects.len());
            for (key, label, list, proj_path) in projects {
                let collapsed = self.collapsed_folders.contains(&key);
                let proj_pinned = self.is_project_pinned(&proj_path);
                let is_active_proj = active_ws_norm
                    .as_deref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(&proj_path));
                let group_top = ui.cursor().top();
                let row_rect = egui::Rect::from_min_size(
                    egui::pos2(ui.cursor().left() + 6.0, ui.cursor().top()),
                    egui::vec2(width - 12.0, 30.0),
                );
                let (_, response) =
                    ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let hovered = ui.rect_contains_pointer(row_rect);
                let hov_t = ui.ctx().animate_bool_responsive(
                    egui::Id::new(("proj-row-hov", &key)),
                    hovered && !is_dragging,
                );
                if hov_t > 0.01 {
                    ui.painter().rect_filled(
                        row_rect,
                        6.0,
                        SURFACE_RAISED.gamma_multiply(hov_t),
                    );
                }
                let folder_rect = egui::Rect::from_center_size(
                    egui::pos2(row_rect.left() + 14.0, row_rect.center().y),
                    egui::vec2(16.0, 16.0),
                );
                theme::folder(
                    ui.painter(),
                    folder_rect,
                    if proj_pinned {
                        GOLD
                    } else if hovered || is_active_proj {
                        TEXT
                    } else {
                        TEXT_SOFT
                    },
                    !collapsed,
                );
                let right_reserve = if proj_pinned || is_active_proj { 44.0 } else { 28.0 };
                let title_rect = egui::Rect::from_min_max(
                    egui::pos2(row_rect.left() + 28.0, row_rect.top() + 2.0),
                    egui::pos2(row_rect.right() - right_reserve, row_rect.bottom() - 2.0),
                );
                self.draw_truncated(
                    ui,
                    title_rect,
                    &label,
                    13.0,
                    if hovered || proj_pinned || is_active_proj {
                        TEXT
                    } else {
                        TEXT_SOFT
                    },
                );
                if proj_pinned && !is_dragging {
                    theme::pin(
                        ui.painter(),
                        egui::pos2(row_rect.right() - 32.0, row_rect.center().y),
                        9.5,
                        GOLD,
                    );
                } else if is_active_proj && !is_dragging {
                    theme::check(
                        ui.painter(),
                        egui::pos2(row_rect.right() - 32.0, row_rect.center().y),
                        10.5,
                        TEXT,
                    );
                }

                let plus_rect = egui::Rect::from_center_size(
                    egui::pos2(row_rect.right() - 14.0, row_rect.center().y),
                    egui::vec2(28.0, 28.0),
                );
                let plus_resp = ui
                    .interact(
                        plus_rect,
                        egui::Id::new(("proj-plus", &key)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr(
                        "New conversation in this project",
                        "Nouvelle conversation dans ce projet",
                    ));
                if (hovered || plus_resp.hovered()) && !is_dragging {
                    if plus_resp.hovered() {
                        ui.painter()
                            .rect_filled(plus_rect, 4.0, egui::Color32::from_white_alpha(20));
                    }
                    theme::plus(
                        ui.painter(),
                        plus_rect,
                        if plus_resp.hovered() { TEXT } else { MUTED },
                        10.0,
                    );
                }
                if !is_dragging && plus_resp.clicked() {
                    self.select_project_workspace(Some(proj_path.clone()));
                    self.collapsed_folders.remove(&key);
                    self.create_conversation(None, Some(proj_path));
                    return;
                }
                if !is_dragging && response.secondary_clicked() {
                    self.toggle_pin_project(Some(proj_path.clone()));
                } else if !is_dragging && response.clicked() {
                    self.select_project_workspace(Some(proj_path.clone()));
                    if collapsed {
                        self.collapsed_folders.remove(&key);
                    } else {
                        self.collapsed_folders.insert(key.clone());
                    }
                }

                if !collapsed {
                    if list.is_empty() {
                        let (empty_r, _) =
                            ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
                        ui.painter().text(
                            egui::pos2(empty_r.left() + 34.0, empty_r.center().y),
                            egui::Align2::LEFT_CENTER,
                            self.tr("No conversations yet", "Aucune conversation"),
                            egui::FontId::proportional(12.0),
                            DIM,
                        );
                    } else {
                        let expanded = self.expanded_folders.contains(&key);
                        let limit = if expanded {
                            list.len()
                        } else {
                            list.len().min(8)
                        };
                        for conversation in list.iter().take(limit) {
                            self.draw_card(ui, width, conversation, true);
                        }
                        if list.len() > 8 {
                            let more = if expanded {
                                self.t("CONVERSATION_PANEL$LESS")
                            } else {
                                self.t("CONVERSATION_PANEL$MORE")
                            };
                            let (m_rect, m_resp) = ui.allocate_exact_size(
                                egui::vec2(width - 20.0, 22.0),
                                egui::Sense::click(),
                            );
                            ui.painter().text(
                                egui::pos2(m_rect.left() + 34.0, m_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                more,
                                egui::FontId::proportional(11.5),
                                if m_resp.hovered() { TEXT } else { DIM },
                            );
                            if m_resp.clicked() {
                                if expanded {
                                    self.expanded_folders.remove(&key);
                                } else {
                                    self.expanded_folders.insert(key.clone());
                                }
                            }
                        }
                    }
                }

                let group_bottom = ui.cursor().top().max(row_rect.bottom());
                let group_rect = egui::Rect::from_min_max(
                    egui::pos2(row_rect.left(), group_top),
                    egui::pos2(row_rect.right(), group_bottom),
                );
                if is_dragging
                    && pointer_pos.is_some_and(|p| list_rect.contains(p) && group_rect.contains(p))
                {
                    self.drag_hovered_project = Some(Some(proj_path.clone()));
                    ui.painter()
                        .rect_filled(row_rect, 6.0, GOLD.gamma_multiply(0.18));
                    ui.painter().rect_stroke(
                        row_rect,
                        6.0,
                        egui::Stroke::new(1.5, GOLD),
                        egui::StrokeKind::Inside,
                    );
                    if !collapsed && group_bottom > row_rect.bottom() + 4.0 {
                        ui.painter().rect_stroke(
                            group_rect,
                            6.0,
                            egui::Stroke::new(1.0, GOLD.gamma_multiply(0.45)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let drop_txt = self.tr("Drop", "Déposer");
                    let drop_font = theme::semibold(10.0);
                    let drop_galley = ui.painter().layout_no_wrap(drop_txt, drop_font, GOLD);
                    let badge_w = drop_galley.size().x + 12.0;
                    let badge_rect = egui::Rect::from_min_size(
                        egui::pos2(row_rect.right() - badge_w - 6.0, row_rect.center().y - 8.5),
                        egui::vec2(badge_w, 17.0),
                    );
                    ui.painter()
                        .rect_filled(badge_rect, 4.0, SURFACE_RAISED);
                    ui.painter().galley(
                        egui::pos2(
                            badge_rect.left() + 6.0,
                            badge_rect.center().y - drop_galley.size().y / 2.0,
                        ),
                        drop_galley,
                        GOLD,
                    );
                }
            }

            if hidden_projects_count > 0 {
                let more_proj_rect = egui::Rect::from_min_size(
                    egui::pos2(ui.cursor().left() + 6.0, ui.cursor().top()),
                    egui::vec2(width - 12.0, 26.0),
                );
                let (_, mp_resp) =
                    ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::click());
                let mp_resp = mp_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if mp_resp.hovered() {
                    ui.painter().rect_filled(more_proj_rect, 6.0, SURFACE_RAISED);
                }
                ui.painter().text(
                    egui::pos2(more_proj_rect.left() + 28.0, more_proj_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!(
                        "+ {} {}",
                        hidden_projects_count,
                        self.tr("more projects…", "autres projets…")
                    ),
                    theme::semibold(11.5),
                    GOLD,
                );
                if mp_resp.clicked() {
                    self.prefs.sidebar_max_projects = 0;
                    self.save_prefs();
                }
            }

            // General / Unassigned Conversations Section at the bottom
            let unassigned = self.unassigned_conversations();
            ui.add_space(10.0);
            let unass_top = ui.cursor().top();
            let (conv_hdr, _) =
                ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::hover());
            ui.painter().text(
                egui::pos2(conv_hdr.left() + 14.0, conv_hdr.center().y),
                egui::Align2::LEFT_CENTER,
                self.t("SIDEBAR$CONVERSATIONS"),
                egui::FontId::proportional(12.0),
                MUTED,
            );
            let add_conv_rect = egui::Rect::from_center_size(
                egui::pos2(conv_hdr.right() - 18.0, conv_hdr.center().y),
                egui::vec2(28.0, 28.0),
            );
            let add_conv_resp = ui
                .interact(
                    add_conv_rect,
                    egui::Id::new("add-unassigned-conv"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(self.tr(
                    "New general conversation",
                    "Nouvelle conversation générale",
                ));
            if add_conv_resp.hovered() && !is_dragging {
                ui.painter().rect_filled(add_conv_rect, 4.0, SURFACE_RAISED);
            }
            theme::plus(
                ui.painter(),
                add_conv_rect,
                if add_conv_resp.hovered() { TEXT } else { MUTED },
                10.0,
            );
            if !is_dragging && add_conv_resp.clicked() {
                self.create_conversation(None, None);
                return;
            }

            if unassigned.is_empty() {
                let (empty_r, _) =
                    ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
                ui.painter().text(
                    egui::pos2(empty_r.left() + 16.0, empty_r.center().y),
                    egui::Align2::LEFT_CENTER,
                    self.tr("No conversations yet", "Aucune conversation"),
                    egui::FontId::proportional(12.0),
                    DIM,
                );
            } else {
                for conversation in unassigned {
                    self.draw_card(ui, width, &conversation, false);
                }
            }

            let unass_bottom = ui.cursor().top().max(conv_hdr.bottom() + 24.0);
            let unass_rect = egui::Rect::from_min_max(
                egui::pos2(conv_hdr.left() + 6.0, unass_top),
                egui::pos2(conv_hdr.right() - 6.0, unass_bottom),
            );
            if is_dragging
                && self.drag_hovered_project.is_none()
                && pointer_pos.is_some_and(|p| list_rect.contains(p) && unass_rect.contains(p))
            {
                self.drag_hovered_project = Some(None);
                let hdr_box = egui::Rect::from_min_max(
                    egui::pos2(conv_hdr.left() + 6.0, conv_hdr.top()),
                    egui::pos2(conv_hdr.right() - 6.0, conv_hdr.bottom()),
                );
                ui.painter()
                    .rect_filled(hdr_box, 6.0, GOLD.gamma_multiply(0.16));
                ui.painter().rect_stroke(
                    hdr_box,
                    6.0,
                    egui::Stroke::new(1.5, GOLD),
                    egui::StrokeKind::Inside,
                );
            }
        } else {
            let list = self.conversations_by_recent();
            if list.is_empty() {
                self.draw_empty(ui);
            }
            for conversation in list {
                self.draw_card(ui, width, &conversation, false);
            }
        }

        if let Some(dragged_id) = self.dragging_conversation_id.clone() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(pos) = pointer_pos {
                let conv_title = self
                    .conversations
                    .iter()
                    .find(|c| c.id == dragged_id)
                    .map(|c| ellipsize(&crate::model::clean_display_title(&c.title), 28))
                    .unwrap_or_else(|| "Conversation".to_string());
                let target_label = match &self.drag_hovered_project {
                    Some(Some(path)) => format!("➔ 📁 {}", crate::model::workspace_label(path)),
                    Some(None) => self.tr("➔ No project", "➔ Sans projet"),
                    None => self.tr("Drag to a project folder...", "Glisser vers un dossier..."),
                };
                let has_target = self.drag_hovered_project.is_some();
                egui::Area::new(egui::Id::new("conv-drag-ghost"))
                    .fixed_pos(pos + egui::vec2(14.0, 10.0))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(SURFACE_RAISED)
                            .stroke(egui::Stroke::new(
                                1.2,
                                if has_target { GOLD } else { BORDER_STRONG },
                            ))
                            .corner_radius(7.0)
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(conv_title)
                                        .font(theme::semibold(12.0))
                                        .color(TEXT),
                                );
                                ui.label(
                                    egui::RichText::new(target_label)
                                        .size(11.0)
                                        .color(if has_target { GOLD } else { MUTED }),
                                );
                            });
                    });
            }
            if !ui.ctx().input(|i| i.pointer.primary_down()) {
                self.dragging_conversation_id = None;
                if let Some(target_ws) = self.drag_hovered_project.take() {
                    self.move_conversation_to_project(dragged_id, target_ws);
                }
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
        let left_pad = if indented { 18.0 } else { 6.0 };
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(ui.cursor().left() + left_pad, ui.cursor().top()),
            egui::vec2((width - left_pad - 6.0).max(40.0), CARD_H),
        );
        let (_, response) =
            ui.allocate_exact_size(egui::vec2(width, CARD_H), egui::Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let active = matches!(&self.screen, Screen::Conversation(id) if id == &conversation.id);
        let is_being_dragged =
            self.dragging_conversation_id.as_deref() == Some(conversation.id.as_str());
        let hovered = (ui.rect_contains_pointer(row_rect) || response.hovered())
            && self.dragging_conversation_id.is_none();
        let hov_t = ui.ctx().animate_bool_responsive(
            egui::Id::new(("conv-card-hov", &conversation.id)),
            hovered,
        );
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
            ui.painter().rect_filled(row_rect, 6.0, SURFACE_RAISED);
        } else if hov_t > 0.01 {
            ui.painter()
                .rect_filled(row_rect, 6.0, SURFACE.gamma_multiply(hov_t));
        }
        let is_running = self.engines.contains_key(&conversation.id)
            || conversation.execution_status.as_deref() == Some("running");
        if is_running || active {
            draw_status_dot(
                ui.painter(),
                egui::pos2(row_rect.left() + 10.0, row_rect.center().y),
                if is_running {
                    DotStatus::Working
                } else {
                    conversation.status_dot()
                },
                conversation.sandbox_status.as_deref(),
            );
        }
        let text_left = if is_running || active {
            row_rect.left() + 20.0
        } else {
            row_rect.left() + 10.0
        };
        let title_color = if conversation.is_archived_status() {
            MUTED
        } else if active || hovered {
            TEXT
        } else {
            TEXT_SOFT
        };
        let title_rect = egui::Rect::from_min_max(
            egui::pos2(text_left, row_rect.top() + 4.0),
            egui::pos2(
                if hovered {
                    row_rect.right() - 62.0
                } else {
                    row_rect.right() - 36.0
                },
                row_rect.bottom() - 4.0,
            ),
        );
        let clean_title = crate::model::clean_display_title(&conversation.title);
        self.draw_truncated(ui, title_rect, &clean_title, 13.0, title_color);

        let is_error = conversation.execution_status.as_deref() == Some("error")
            || conversation.sandbox_status.as_deref() == Some("ERROR");
        let mut right_x = row_rect.right() - 8.0;
        if is_error && !hovered {
            let label = self.t("COMMON$ERROR");
            let font = egui::FontId::proportional(9.5);
            let galley =
                ui.painter()
                    .layout_no_wrap(label, font, egui::Color32::WHITE);
            let w = galley.size().x + 12.0;
            let badge = egui::Rect::from_min_size(
                egui::pos2(right_x - w, row_rect.center().y - 7.5),
                egui::vec2(w, 15.0),
            );
            ui.painter().rect_filled(badge, 7.0, RED);
            ui.painter().galley(
                egui::pos2(badge.left() + 6.0, badge.center().y - 5.5),
                galley,
                egui::Color32::WHITE,
            );
            right_x -= w + 6.0;
        }

        let mut pin_clicked = false;
        let mut menu_clicked = false;
        let mut over_action_btn = false;
        if hovered {
            let pin_rect = egui::Rect::from_center_size(
                egui::pos2(row_rect.right() - 44.0, row_rect.center().y),
                egui::vec2(28.0, 28.0),
            );
            let pin_resp = ui
                .interact(
                    pin_rect,
                    egui::Id::new(("pin", &conversation.id)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if pin_resp.hovered() {
                over_action_btn = true;
                ui.painter()
                    .rect_filled(pin_rect, 5.0, egui::Color32::from_white_alpha(18));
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
                egui::vec2(28.0, 28.0),
            );
            let menu_resp = ui
                .interact(
                    menu_rect,
                    egui::Id::new(("menu", &conversation.id)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if menu_resp.hovered() {
                over_action_btn = true;
                ui.painter()
                    .rect_filled(menu_rect, 5.0, egui::Color32::from_white_alpha(18));
            }
            theme::more(
                ui.painter(),
                menu_rect.center(),
                if menu_resp.hovered() { TEXT } else { MUTED },
            );
            menu_clicked = menu_resp.clicked();
            menu_resp.on_hover_text(self.t("COMMON$MORE_OPTIONS"));
        } else {
            let time = relative_time(&conversation.updated_at);
            if !time.is_empty() {
                ui.painter().text(
                    egui::pos2(right_x, row_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    time,
                    egui::FontId::proportional(11.0),
                    DIM,
                );
            }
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
            concat!("v", env!("CARGO_PKG_VERSION")),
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
                        .add_enabled(!self.github_busy && has_any_input, egui::Button::new(save_label))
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
                        self.confirm = Some(ConfirmKind::RemoveGitHubToken { is_org: false });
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
        let mut to_remove: Option<(String, String)> = None;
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
                                                .add(
                                                    egui::Button::new(
                                                        self.tr("Remove", "Retirer"),
                                                    )
                                                    .min_size(egui::vec2(28.0, 28.0)),
                                                )
                                                .clicked()
                                            {
                                                to_remove = Some((
                                                    self.github.repos[index].id.clone(),
                                                    self.github.repos[index].full_name.clone(),
                                                ));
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
                        self.open_folder_picker(
                            &self.ctx.clone(),
                            FolderPickTarget::GitHubRepoLocalPath,
                        );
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

        // ── 4. Auto-Updater (GitHub Releases publiques · MyMasha/mashflow) ──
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
                            "Auto-Updater · GitHub Releases (MyMasha/mashflow)",
                            "Auto-Updater · Releases GitHub (MyMasha/mashflow)",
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
                                    "Downloading & installing update from GitHub Releases…",
                                    "Téléchargement et installation depuis les Releases GitHub…",
                                )
                            } else {
                                self.tr(
                                    "Checking public GitHub Releases (MyMasha/mashflow)…",
                                    "Vérification des Releases GitHub publiques (MyMasha/mashflow)…",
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
                    let cur = crate::updater::CURRENT_VERSION;
                    ui.label(
                        egui::RichText::new(if info.update_available {
                            format!(
                                "⬆ Mise à jour v{} disponible ({}) : {}",
                                info.remote_version, info.short_sha, info.commit_message
                            )
                        } else {
                            format!(
                                "✓ MashFlow v{cur} est à jour (dernière release : v{})",
                                info.remote_version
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
                                "↻ Check GitHub Releases",
                                "↻ Vérifier les Releases GitHub",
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
                    if ui
                        .add_enabled(
                            !busy && has_update,
                            egui::Button::new(self.tr(
                                "⬆ Install latest release",
                                "⬆ Installer la dernière release",
                            )),
                        )
                        .clicked()
                    {
                        self.trigger_apply_update();
                    }
                });
            });

        if let Some((id, full_name)) = to_remove {
            self.confirm = Some(ConfirmKind::RemoveGitHubRepo { id, full_name });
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
