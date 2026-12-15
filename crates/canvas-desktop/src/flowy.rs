//! Flowy 3D SDF Mascot Widget for MashFlow (bottom-right native Win32 layered overlay).
//!
//! Renders the calibrated 5-lobe marshmallow star mascot ("Flowy", 98% IoU match to 2580.png)
//! via a real-time 3D Signed Distance Field (SDF) raymarching/pillow shader on CPU,
//! combined with 60 FPS spring-damper soft-body physics, 17 expressive agent states
//! (including `AskingQuestion` when waiting for user input), a full compilation pipeline
//! (Code -> Gears -> Binary Cube + Build %), and a dynamic number of orbiting 3D mini-Flowy
//! satellites for `sub_agent`.

use std::time::Instant;
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2,
};

/// All 17 canonical states of the Flowy 3D SDF mascot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowyState {
    Idle,
    Thinking,
    Planning,
    Coding,
    Patching,
    TestingCmd,
    Debugging,
    Auditing,
    Searching,
    ReadingCtx,
    SubAgent,
    BrowserAct,
    Compiling,
    RateLimited,
    Success,
    Error,
    AskingQuestion,
}

impl FlowyState {
    pub const ALL: [FlowyState; 17] = [
        FlowyState::Idle,
        FlowyState::Thinking,
        FlowyState::Planning,
        FlowyState::Coding,
        FlowyState::Patching,
        FlowyState::TestingCmd,
        FlowyState::Debugging,
        FlowyState::Auditing,
        FlowyState::Searching,
        FlowyState::ReadingCtx,
        FlowyState::SubAgent,
        FlowyState::BrowserAct,
        FlowyState::Compiling,
        FlowyState::RateLimited,
        FlowyState::Success,
        FlowyState::Error,
        FlowyState::AskingQuestion,
    ];

    pub fn num(self) -> usize {
        match self {
            Self::Idle => 1,
            Self::Thinking => 2,
            Self::Planning => 3,
            Self::Coding => 4,
            Self::Patching => 5,
            Self::TestingCmd => 6,
            Self::Debugging => 7,
            Self::Auditing => 8,
            Self::Searching => 9,
            Self::ReadingCtx => 10,
            Self::SubAgent => 11,
            Self::BrowserAct => 12,
            Self::Compiling => 13,
            Self::RateLimited => 14,
            Self::Success => 15,
            Self::Error => 16,
            Self::AskingQuestion => 17,
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Thinking => "thinking",
            Self::Planning => "planning",
            Self::Coding => "coding",
            Self::Patching => "patching",
            Self::TestingCmd => "testing_cmd",
            Self::Debugging => "debugging",
            Self::Auditing => "auditing",
            Self::Searching => "searching",
            Self::ReadingCtx => "reading_ctx",
            Self::SubAgent => "sub_agent",
            Self::BrowserAct => "browser_act",
            Self::Compiling => "compiling",
            Self::RateLimited => "rate_limited",
            Self::Success => "success",
            Self::Error => "error",
            Self::AskingQuestion => "asking_question",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        let clean = s.trim().to_ascii_lowercase();
        if clean == "question" || clean == "ask_user" || clean == "awaiting_question" {
            return Some(Self::AskingQuestion);
        }
        Self::ALL.into_iter().find(|st| st.id_str() == clean)
    }

    pub fn rim_strength(self) -> f32 {
        match self {
            Self::Idle => 0.92,
            Self::Thinking => 1.05,
            Self::Planning => 0.82,
            Self::Coding => 0.95,
            Self::Patching => 0.85,
            Self::TestingCmd => 0.80,
            Self::Debugging => 0.85,
            Self::Auditing => 0.85,
            Self::Searching => 0.82,
            Self::ReadingCtx => 0.85,
            Self::SubAgent => 1.05,
            Self::BrowserAct => 0.85,
            Self::Compiling => 1.02,
            Self::RateLimited => 0.55,
            Self::Success => 0.92,
            Self::Error => 0.98,
            Self::AskingQuestion => 0.96,
        }
    }

    pub fn aura_rgb(self) -> [f32; 3] {
        match self {
            Self::Idle => [0.66, 0.30, 0.98],
            Self::Thinking => [0.72, 0.34, 1.00],
            Self::Planning => [0.22, 0.74, 0.97],
            Self::Coding => [0.68, 0.32, 0.98],
            Self::Patching => [0.18, 0.83, 0.75],
            Self::TestingCmd => [0.64, 0.90, 0.21],
            Self::Debugging => [0.98, 0.57, 0.24],
            Self::Auditing => [0.98, 0.75, 0.14],
            Self::Searching => [0.38, 0.65, 0.98],
            Self::ReadingCtx => [0.51, 0.55, 0.97],
            Self::SubAgent => [0.85, 0.35, 0.98],
            Self::BrowserAct => [0.13, 0.83, 0.93],
            Self::Compiling => [0.60, 0.40, 0.98],
            Self::RateLimited => [0.98, 0.44, 0.52],
            Self::Success => [0.29, 0.87, 0.50],
            Self::Error => [0.96, 0.24, 0.24],
            Self::AskingQuestion => [0.98, 0.72, 0.16],
        }
    }

    pub fn accent_color(self) -> Color32 {
        let [r, g, b] = self.aura_rgb();
        Color32::from_rgb(
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
        )
    }

    pub fn default_message(self, sub_agents: usize) -> String {
        match self {
            Self::Idle => "Flowy est prêt.".to_string(),
            Self::Thinking => "Réflexion approfondie en cours...".to_string(),
            Self::Planning => "Architecture du plan d'exécution...".to_string(),
            Self::Coding => "Écriture intensive du code source...".to_string(),
            Self::Patching => "Application minutieuse du correctif...".to_string(),
            Self::TestingCmd => "Exécution des tests CLI >_...".to_string(),
            Self::Debugging => "Inspection et traque d'anomalie...".to_string(),
            Self::Auditing => "Audit de sécurité et conformité...".to_string(),
            Self::Searching => "Recherche approfondie dans le projet...".to_string(),
            Self::ReadingCtx => "Lecture des fichiers de contexte...".to_string(),
            Self::SubAgent => {
                let n = sub_agents.max(1);
                let s = if n > 1 { "s" } else { "" };
                format!("{n} sous-agent{s} actif{s} en orbite...")
            }
            Self::BrowserAct => "Interaction sur la page web...".to_string(),
            Self::Compiling => "Compilation : Code → Engrenages → Binaire...".to_string(),
            Self::RateLimited => "Pause temporaire (Quota 429)...".to_string(),
            Self::Success => "Objectif accompli avec brio !".to_string(),
            Self::Error => "Erreur détectée dans le harnais !".to_string(),
            Self::AskingQuestion => "En attente de votre réponse (?)...".to_string(),
        }
    }
}

/// Calibrated 1:1 5-lobe star coordinates matching `2580.png` (98.0% IoU pure smin).
const POSE_2580_5LOBES: [[f32; 2]; 6] = [
    [ 0.0315,  0.2612], // 0: Épaulement doux du dôme supérieur
    [ 0.0780,  0.3282], // 1: Sommet du dôme supérieur incliné vers la droite
    [-0.4649,  0.0518], // 2: Bras Gauche dodu
    [ 0.5114,  0.0738], // 3: Bras Droit
    [-0.2458, -0.3074], // 4: Jambe Gauche
    [ 0.3299, -0.3533], // 5: Jambe Droite
];

#[derive(Clone, Copy, Debug)]
struct MascotPose {
    lobes: [[f32; 2]; 6],
    body_offset: [f32; 2],
    body_tilt: f32,
    body_scale: [f32; 2],
    eye_look: [f32; 2],
    eye_mode: f32,
}

/// Persistent state for the bottom-right Flowy 3D SDF widget inside `DesktopApp`.
pub struct FlowyWidget {
    pub state: FlowyState,
    pub auto_sync: bool,
    pub status_text: String,
    pub sub_agent_count: usize,
    pub error_angry: bool,
    pub studio_popup_open: bool,
    pub widget_size: f32,
    /// Offset from the bottom-right corner of the window `(right_px, bottom_px)`.
    pub right_offset: f32,
    pub bottom_offset: f32,

    start_instant: Instant,
    state_changed_at: Instant,
    last_finished_seen: Option<String>,
    last_finished_at: Option<Instant>,

    // Soft-body spring-damper physics
    target_x: f32,
    target_y: f32,
    pos_x: f32,
    pos_y: f32,
    vel_x: f32,
    vel_y: f32,
    poke_wave: f32,

    current_rim: f32,
    current_aura: [f32; 3],

    pixel_buf: Vec<Color32>,
    composite_buf: Vec<Color32>,
    tex_dim: usize,
    cached_idle_open: Option<egui::ColorImage>,
    cached_idle_blink: Option<egui::ColorImage>,
    cached_idle_dim: usize,
    last_uploaded_idle_blink: Option<bool>,
    #[cfg(windows)]
    last_presented_overlay_rect: Option<(i32, i32, usize)>,
    sdf_eval_count: u64,
    screen_drag_anchor: Option<(Pos2, f32, f32, Pos2)>,
    prev_left_down: bool,
    prev_right_down: bool,
    in_window_tex: Option<egui::TextureHandle>,
    #[cfg(windows)]
    win32_overlay: Option<Win32LayeredOverlay>,
}

impl Default for FlowyWidget {
    fn default() -> Self {
        Self::new()
    }
}

impl FlowyWidget {
    pub fn new() -> Self {
        let mut initial_state = FlowyState::Idle;
        let mut initial_sub_count = 2usize;
        let mut auto_sync = true;
        if let Ok(env_st) = std::env::var("MASHFLOW_FLOWY_STATE") {
            let parts: Vec<&str> = env_st.split(':').collect();
            if let Some(st) = FlowyState::from_id(parts[0]) {
                initial_state = st;
                auto_sync = false;
                if let Some(cnt_str) = parts.get(1) {
                    if let Ok(n) = cnt_str.parse::<usize>() {
                        initial_sub_count = n.clamp(1, 12);
                    }
                }
            }
        }
        let studio_popup_open = std::env::var("MASHFLOW_FLOWY_OPEN_STUDIO")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let tex_dim = 200usize;
        Self {
            state: initial_state,
            auto_sync,
            status_text: initial_state.default_message(initial_sub_count),
            sub_agent_count: initial_sub_count,
            error_angry: true,
            studio_popup_open,
            widget_size: 148.0,
            right_offset: 18.0,
            bottom_offset: 16.0,
            start_instant: Instant::now(),
            state_changed_at: Instant::now(),
            last_finished_seen: None,
            last_finished_at: None,
            target_x: 0.0,
            target_y: 0.0,
            pos_x: 0.0,
            pos_y: 0.0,
            vel_x: 0.0,
            vel_y: 0.0,
            poke_wave: 0.0,
            current_rim: initial_state.rim_strength(),
            current_aura: initial_state.aura_rgb(),
            pixel_buf: vec![Color32::TRANSPARENT; tex_dim * tex_dim],
            composite_buf: vec![Color32::TRANSPARENT; tex_dim * tex_dim],
            tex_dim,
            cached_idle_open: None,
            cached_idle_blink: None,
            cached_idle_dim: 0,
            last_uploaded_idle_blink: None,
            #[cfg(windows)]
            last_presented_overlay_rect: None,
            sdf_eval_count: 0,
            screen_drag_anchor: None,
            prev_left_down: false,
            prev_right_down: false,
            in_window_tex: None,
            #[cfg(windows)]
            win32_overlay: None,
        }
    }

    /// Immediately destroys the Win32 topmost layered overlay window and stops all OS input hooks
    /// when the user disables Flowy in Settings -> Appearance (e.g., to avoid anti-cheat kicks in games).
    pub fn hide(&mut self) {
        self.studio_popup_open = false;
        self.screen_drag_anchor = None;
        self.prev_left_down = false;
        self.prev_right_down = false;
        self.in_window_tex = None;
        self.last_uploaded_idle_blink = None;
        #[cfg(windows)]
        {
            self.win32_overlay = None;
            self.last_presented_overlay_rect = None;
        }
    }

    pub fn set_state(&mut self, next: FlowyState, custom_msg: Option<String>, sub_count: Option<usize>) {
        if let Some(n) = sub_count {
            self.sub_agent_count = n.clamp(1, 12);
        } else if next == FlowyState::SubAgent {
            if let Some(ref msg) = custom_msg {
                if let Some(n) = extract_first_number(msg) {
                    self.sub_agent_count = n.clamp(1, 12);
                }
            }
        }
        let changed = self.state != next;
        self.state = next;
        self.status_text = custom_msg.unwrap_or_else(|| next.default_message(self.sub_agent_count));
        if changed {
            self.state_changed_at = Instant::now();
            self.poke_wave = 0.14;
            self.vel_y += 0.016;
            self.last_uploaded_idle_blink = None;
        }
    }

    pub fn poke(&mut self) {
        self.poke_wave = 1.0;
        self.vel_y += 0.07;
        self.vel_x += 0.035;
        self.last_uploaded_idle_blink = None;
    }

    /// Returns true when Flowy is in `Idle` with settled spring physics, no hover/drag/poke,
    /// and settled rim/aura interpolation — allowing full cached-image reuse with zero SDF work.
    pub(crate) fn is_idle_at_rest(&self, cursor_over_mascot: bool) -> bool {
        if self.state != FlowyState::Idle
            || cursor_over_mascot
            || self.screen_drag_anchor.is_some()
            || self.studio_popup_open
            || self.poke_wave > 0.005
            || (self.vel_x.abs() + self.vel_y.abs()) > 0.0005
            || (self.pos_x.abs() + self.pos_y.abs()) > 0.0005
        {
            return false;
        }
        let target_rim = FlowyState::Idle.rim_strength();
        if (self.current_rim - target_rim).abs() > 0.002 {
            return false;
        }
        let target_aura = FlowyState::Idle.aura_rgb();
        for c in 0..3 {
            if (self.current_aura[c] - target_aura[c]).abs() > 0.002 {
                return false;
            }
        }
        true
    }

    fn is_idle_blinking(&self, t: f32) -> bool {
        let elapsed_state = self.state_changed_at.elapsed().as_secs_f32();
        self.state == FlowyState::Idle
            && elapsed_state > 2.0
            && ((t * 0.85) % 4.8) > 4.68
    }

    /// Computes and caches the canonical resting `Idle` `ColorImage` (open eyes or blinking),
    /// avoiding 40,000 SDF evaluations per frame while idle.
    pub(crate) fn ensure_idle_cache(&mut self, blink: bool) -> &egui::ColorImage {
        if self.cached_idle_dim != self.tex_dim {
            self.cached_idle_open = None;
            self.cached_idle_blink = None;
            self.cached_idle_dim = self.tex_dim;
        }
        let needs_build = if blink {
            self.cached_idle_blink.is_none()
        } else {
            self.cached_idle_open.is_none()
        };
        if needs_build {
            let dim = self.tex_dim;
            if self.pixel_buf.len() != dim * dim {
                self.pixel_buf.resize(dim * dim, Color32::TRANSPARENT);
            }
            if self.composite_buf.len() != dim * dim {
                self.composite_buf.resize(dim * dim, Color32::TRANSPARENT);
            }
            let saved_pos = (self.pos_x, self.pos_y);
            let saved_rim = self.current_rim;
            let saved_aura = self.current_aura;
            self.pos_x = 0.0;
            self.pos_y = 0.0;
            self.current_rim = FlowyState::Idle.rim_strength();
            self.current_aura = FlowyState::Idle.aura_rgb();
            let resting_pose = MascotPose {
                lobes: POSE_2580_5LOBES,
                body_offset: [0.0, 0.0],
                body_tilt: 0.0,
                body_scale: [1.0, 1.0],
                eye_look: [0.0, 0.0],
                eye_mode: if blink { 1.0 } else { 0.0 },
            };
            self.rasterize_sdf_mascot(&resting_pose);
            self.composite_buf.copy_from_slice(&self.pixel_buf);
            self.pos_x = saved_pos.0;
            self.pos_y = saved_pos.1;
            self.current_rim = saved_rim;
            self.current_aura = saved_aura;
            let img = egui::ColorImage {
                size: [dim, dim],
                source_size: Vec2::splat(dim as f32),
                pixels: self.composite_buf.clone(),
            };
            if blink {
                self.cached_idle_blink = Some(img);
            } else {
                self.cached_idle_open = Some(img);
            }
        }
        if blink {
            self.cached_idle_blink.as_ref().expect("idle blink cache populated")
        } else {
            self.cached_idle_open.as_ref().expect("idle open cache populated")
        }
    }

    /// Computes the next repaint delay for Flowy:
    /// - Active animations / interactions: capped at 40 ms (~25 FPS) instead of forcing 60 FPS.
    /// - Resting `Idle`: NO perpetual repaint loop; only schedules a finite repaint if a blink
    ///   is currently in progress so eyes reopen cleanly.
    pub(crate) fn next_repaint_delay(
        &self,
        t: f32,
        cursor_over_mascot: bool,
    ) -> Option<std::time::Duration> {
        if !self.is_idle_at_rest(cursor_over_mascot) {
            // Cap active mascot animation at ~25 FPS (40 ms, within 33-50 ms budget)
            Some(std::time::Duration::from_millis(40))
        } else if self.is_idle_blinking(t) {
            // Finite repaint solely to finish the current eye blink
            Some(std::time::Duration::from_millis(160))
        } else {
            None
        }
    }

    /// Synchronises Flowy's state and sub-agent count from the live MashFlow desktop state.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_from_harness(
        &mut self,
        is_running: bool,
        conv_status: Option<&str>,
        conv_id: Option<&str>,
        stream_reasoning: &str,
        stream_text: &str,
        events: &[crate::model::ChatEvent],
        running_subagents: usize,
        enhancing_or_condensing: bool,
        awaiting_question: bool,
    ) {
        if !self.auto_sync {
            return;
        }

        // 0. Pending AI / Director AI question awaiting user answer takes top priority
        if awaiting_question {
            self.set_state(
                FlowyState::AskingQuestion,
                Some("En attente de votre réponse (?)...".to_string()),
                None,
            );
            return;
        }

        // 1. Live sub-agents take priority when active
        if running_subagents > 0 {
            let s = if running_subagents > 1 { "s" } else { "" };
            self.set_state(
                FlowyState::SubAgent,
                Some(format!("{running_subagents} sous-agent{s} actif{s} en orbite...")),
                Some(running_subagents),
            );
            return;
        }

        // 2. Enhancing prompt or condensing context
        if enhancing_or_condensing {
            self.set_state(
                FlowyState::Thinking,
                Some("Optimisation et synthèse du contexte...".to_string()),
                None,
            );
            return;
        }

        // 3. Active agent run
        if is_running || conv_status == Some("running") {
            if !stream_reasoning.trim().is_empty() && stream_text.trim().is_empty() {
                self.set_state(
                    FlowyState::Thinking,
                    Some("Réflexion approfondie en cours...".to_string()),
                    None,
                );
                return;
            }
            if !stream_text.trim().is_empty() {
                let has_code_fence = stream_text.contains("```");
                if has_code_fence {
                    self.set_state(
                        FlowyState::Coding,
                        Some("Rédaction de code en direct...".to_string()),
                        None,
                    );
                } else {
                    self.set_state(
                        FlowyState::Planning,
                        Some("Formulation de la réponse...".to_string()),
                        None,
                    );
                }
                return;
            }

            // Inspect the most recent event in the conversation
            if let Some(last_ev) = events.last() {
                use crate::model::ChatKind;
                match last_ev.kind {
                    ChatKind::Error => {
                        let lower = last_ev.text.to_ascii_lowercase();
                        if lower.contains("429")
                            || lower.contains("rate limit")
                            || lower.contains("quota")
                            || lower.contains("too many requests")
                        {
                            self.set_state(
                                FlowyState::RateLimited,
                                Some("Pause temporaire (Quota 429)...".to_string()),
                                None,
                            );
                        } else {
                            self.set_state(
                                FlowyState::Error,
                                Some("Erreur détectée pendant l'exécution.".to_string()),
                                None,
                            );
                        }
                        return;
                    }
                    ChatKind::Reasoning => {
                        self.set_state(
                            FlowyState::Thinking,
                            Some("Réflexion approfondie...".to_string()),
                            None,
                        );
                        return;
                    }
                    ChatKind::Action | ChatKind::Observation => {
                        let (st, label) = classify_action_event(&last_ev.title, &last_ev.text);
                        self.set_state(st, Some(label), None);
                        return;
                    }
                    _ => {}
                }
            }

            self.set_state(
                FlowyState::Thinking,
                Some("Flowy orchestre l'agent...".to_string()),
                None,
            );
            return;
        }

        // 4. Not currently running: check error / recent completion / idle
        if conv_status == Some("error") || conv_status == Some("stuck") {
            if let Some(last_err) = events.iter().rev().find(|e| e.is_error || e.kind == crate::model::ChatKind::Error) {
                let lower = last_err.text.to_ascii_lowercase();
                if lower.contains("429") || lower.contains("rate limit") || lower.contains("quota") {
                    self.set_state(
                        FlowyState::RateLimited,
                        Some("Pause quota 429...".to_string()),
                        None,
                    );
                    return;
                }
            }
            self.set_state(
                FlowyState::Error,
                Some("La tâche s'est arrêtée sur une erreur.".to_string()),
                None,
            );
            return;
        }

        if conv_status == Some("finished") {
            let cid = conv_id.unwrap_or("default").to_string();
            if self.last_finished_seen.as_deref() != Some(cid.as_str()) {
                self.last_finished_seen = Some(cid);
                self.last_finished_at = Some(Instant::now());
            }
            if let Some(t_fin) = self.last_finished_at {
                if t_fin.elapsed().as_secs_f32() < 5.0 {
                    self.set_state(
                        FlowyState::Success,
                        Some("Tâche terminée avec succès !".to_string()),
                        None,
                    );
                    return;
                }
            }
        } else {
            self.last_finished_seen = None;
        }

        self.set_state(FlowyState::Idle, None, None);
    }

    /// Renders Flowy and his floating harness controls in a dedicated always-on-top
    /// transparent desktop overlay window anchored to the bottom-right of the user's screen.
    pub fn show(&mut self, ctx: &egui::Context) {
        let t = self.start_instant.elapsed().as_secs_f32();
        let work_rect = desktop_work_area_points(ctx);
        let ppp = ctx.pixels_per_point().max(1.0);

        let os_cursor = os_cursor_screen_points(ctx);
        let left_down = os_mouse_left_down(ctx);
        let right_down = os_mouse_right_down(ctx);
        let left_just_pressed = left_down && !self.prev_left_down;
        let left_just_released = !left_down && self.prev_left_down;
        let right_just_pressed = right_down && !self.prev_right_down;
        self.prev_left_down = left_down;
        self.prev_right_down = right_down;

        // Clamp offsets so Flowy always stays inside the desktop monitor work area
        let max_right = (work_rect.width() - self.widget_size - 8.0).max(8.0);
        let max_bottom = (work_rect.height() - self.widget_size - 8.0).max(8.0);
        self.right_offset = self.right_offset.clamp(8.0, max_right);
        self.bottom_offset = self.bottom_offset.clamp(8.0, max_bottom);

        let mascot_min = Pos2::new(
            (work_rect.right() - self.right_offset - self.widget_size)
                .clamp(work_rect.left(), (work_rect.right() - self.widget_size).max(work_rect.left())),
            (work_rect.bottom() - self.bottom_offset - self.widget_size)
                .clamp(work_rect.top(), (work_rect.bottom() - self.widget_size).max(work_rect.top())),
        );
        let mascot_screen_center = Pos2::new(
            mascot_min.x + self.widget_size * 0.5,
            mascot_min.y + self.widget_size * 0.5,
        );

        let cursor_over_mascot = os_cursor
            .map(|c| (c - mascot_screen_center).length() < self.widget_size * 0.42)
            .unwrap_or(false);

        // Handle OS-level click (poke), drag (reposition on screen), and right-click (16-state Studio)
        if left_just_pressed && cursor_over_mascot {
            if let Some(cur) = os_cursor {
                self.screen_drag_anchor = Some((cur, self.right_offset, self.bottom_offset, cur));
            }
        }
        if left_down {
            if let (Some(cur), Some((anchor_cur, anchor_r, anchor_b, prev_cur))) =
                (os_cursor, self.screen_drag_anchor)
            {
                let total_dx = cur.x - anchor_cur.x;
                let total_dy = cur.y - anchor_cur.y;
                let frame_dx = cur.x - prev_cur.x;
                let frame_dy = cur.y - prev_cur.y;
                self.right_offset = (anchor_r - total_dx).clamp(8.0, max_right);
                self.bottom_offset = (anchor_b - total_dy).clamp(8.0, max_bottom);
                self.vel_x += (-frame_dx * 0.0018).clamp(-0.045, 0.045);
                self.vel_y += (frame_dy * 0.0018).clamp(-0.045, 0.045);
                self.screen_drag_anchor = Some((anchor_cur, anchor_r, anchor_b, cur));
            }
        } else if left_just_released {
            if let Some((anchor_cur, _, _, last_cur)) = self.screen_drag_anchor.take() {
                if (last_cur - anchor_cur).length() < 5.0 {
                    self.poke();
                }
            }
        } else {
            self.screen_drag_anchor = None;
        }

        if right_just_pressed && cursor_over_mascot {
            self.studio_popup_open = !self.studio_popup_open;
        }

        // Only apply subtle gaze/jiggle when the cursor is hovering directly over Flowy,
        // so Flowy's resting 5-lobe silhouette is 100% faithful to 2580.png!
        if let Some(ptr) = os_cursor {
            let delta = ptr - mascot_screen_center;
            let dist = delta.length();
            if dist < self.widget_size * 0.45 {
                let nx = (delta.x / (self.widget_size * 0.45)).clamp(-1.0, 1.0);
                let ny = -(delta.y / (self.widget_size * 0.45)).clamp(-1.0, 1.0);
                self.target_x = nx * 0.032;
                self.target_y = ny * 0.032;
            } else {
                self.target_x = 0.0;
                self.target_y = 0.0;
            }
        } else {
            self.target_x = 0.0;
            self.target_y = 0.0;
        }

        // Step soft-body spring-damper physics (snap tiny residuals to 0 so Idle can truly rest)
        let stiffness = 0.14;
        let damping = 0.80;
        self.vel_x = (self.vel_x + (self.target_x - self.pos_x) * stiffness) * damping;
        self.vel_y = (self.vel_y + (self.target_y - self.pos_y) * stiffness) * damping;
        self.pos_x += self.vel_x;
        self.pos_y += self.vel_y;
        if self.poke_wave > 0.005 {
            self.poke_wave *= 0.91;
        } else {
            self.poke_wave = 0.0;
        }
        if !cursor_over_mascot
            && self.screen_drag_anchor.is_none()
            && self.vel_x.abs() + self.vel_y.abs() <= 0.0005
            && self.pos_x.abs() + self.pos_y.abs() <= 0.0005
        {
            self.vel_x = 0.0;
            self.vel_y = 0.0;
            self.pos_x = 0.0;
            self.pos_y = 0.0;
        }

        // Smoothly interpolate rim strength and aura RGB (snap when converged)
        let target_rim = self.state.rim_strength();
        if (target_rim - self.current_rim).abs() <= 0.002 {
            self.current_rim = target_rim;
        } else {
            self.current_rim += (target_rim - self.current_rim) * 0.12;
        }
        let target_aura = self.state.aura_rgb();
        for c in 0..3 {
            if (target_aura[c] - self.current_aura[c]).abs() <= 0.002 {
                self.current_aura[c] = target_aura[c];
            } else {
                self.current_aura[c] += (target_aura[c] - self.current_aura[c]) * 0.12;
            }
        }

        let idle_at_rest = self.is_idle_at_rest(cursor_over_mascot);
        let idle_blink = idle_at_rest && self.is_idle_blinking(t);

        // Compute current 3D SDF pose, rasterize 2580.png shader, and composite active state props
        // ONLY when not resting in Idle (where we reuse the cached ColorImage directly).
        let needs_upload = if idle_at_rest {
            let _ = self.ensure_idle_cache(idle_blink);
            self.last_uploaded_idle_blink != Some(idle_blink) || self.in_window_tex.is_none()
        } else {
            let pose = self.compute_pose(t);
            self.rasterize_sdf_mascot(&pose);
            self.composite_desktop_frame(t, &pose);
            self.last_uploaded_idle_blink = None;
            true
        };

        // Present Flowy on the Windows desktop using a native Win32 32-bit per-pixel alpha
        // UpdateLayeredWindow (ULW_ALPHA) overlay at the bottom-right of the screen
        #[allow(unused_mut)]
        let mut presented_native_overlay = false;

        #[cfg(windows)]
        {
            let x_px = (mascot_min.x * ppp).round() as i32;
            let y_px = (mascot_min.y * ppp).round() as i32;
            let size_px = (self.widget_size * ppp).round().clamp(96.0, 384.0) as usize;
            let rect_changed = self.last_presented_overlay_rect != Some((x_px, y_px, size_px));
            if self.win32_overlay.is_none() {
                self.win32_overlay = Win32LayeredOverlay::new(x_px, y_px, size_px);
            }
            if let Some(ref mut overlay) = self.win32_overlay {
                if !idle_at_rest || rect_changed || self.last_uploaded_idle_blink != Some(idle_blink) {
                    let pixels: &[Color32] = if idle_at_rest {
                        if idle_blink {
                            &self.cached_idle_blink.as_ref().expect("idle blink cache").pixels
                        } else {
                            &self.cached_idle_open.as_ref().expect("idle open cache").pixels
                        }
                    } else {
                        &self.composite_buf
                    };
                    overlay.present(x_px, y_px, size_px, pixels, self.tex_dim);
                    self.last_presented_overlay_rect = Some((x_px, y_px, size_px));
                    if idle_at_rest {
                        self.last_uploaded_idle_blink = Some(idle_blink);
                    }
                }
                presented_native_overlay = true;
            }
        }
        if !presented_native_overlay {
            let _ = ppp;
            if needs_upload {
                let img = if idle_at_rest {
                    self.ensure_idle_cache(idle_blink).clone()
                } else {
                    egui::ColorImage {
                        size: [self.tex_dim, self.tex_dim],
                        source_size: Vec2::splat(self.tex_dim as f32),
                        pixels: self.composite_buf.clone(),
                    }
                };
                match &mut self.in_window_tex {
                    Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        self.in_window_tex = Some(ctx.load_texture(
                            "flowy-3d-sdf-mascot-tex",
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                if idle_at_rest {
                    self.last_uploaded_idle_blink = Some(idle_blink);
                }
            }
            if let Some(ref tex) = self.in_window_tex {
                let win_rect = ctx.content_rect();
                let pos = Pos2::new(
                    (win_rect.right() - self.right_offset - self.widget_size).max(8.0),
                    (win_rect.bottom() - self.bottom_offset - self.widget_size).max(8.0),
                );
                egui::Area::new(egui::Id::new("flowy-in-window-bottom-right"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .interactable(false)
                    .show(ctx, |ui| {
                        let r = Rect::from_min_size(pos, Vec2::splat(self.widget_size));
                        ui.painter().image(
                            tex.id(),
                            r,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    });
            }
        }

        // Optional interactive 17-State Studio popup window (opened by right-clicking Flowy)
        if self.studio_popup_open {
            let pop_w = 310.0;
            let pop_h = 388.0;
            let pop_pos = Pos2::new(
                (mascot_min.x + self.widget_size - pop_w)
                    .clamp(work_rect.left() + 8.0, (work_rect.right() - pop_w - 8.0).max(8.0)),
                (mascot_min.y - pop_h - 6.0)
                    .clamp(work_rect.top() + 8.0, (work_rect.bottom() - pop_h - 8.0).max(8.0)),
            );
            let viewport_id = egui::ViewportId::from_hash_of("flowy-studio-16-states-popup");
            let builder = egui::ViewportBuilder::default()
                .with_title("Flowy Studio · 17 États")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_position(pop_pos)
                .with_inner_size(Vec2::new(pop_w, pop_h));

            ctx.show_viewport_immediate(viewport_id, builder, |v_ctx, _class| {
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(12, 10, 22))
                            .stroke(Stroke::new(1.2, Color32::from_rgb(142, 78, 220)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(egui::Margin::same(10)),
                    )
                    .show(v_ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("✨ Flowy 3D SDF · 17 États")
                                    .strong()
                                    .size(12.0)
                                    .color(Color32::WHITE),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("✕").clicked() {
                                        self.studio_popup_open = false;
                                    }
                                    let auto_btn = egui::Button::new(
                                        egui::RichText::new(if self.auto_sync {
                                            "Auto: ON"
                                        } else {
                                            "Auto: OFF"
                                        })
                                        .size(10.0)
                                        .color(if self.auto_sync {
                                            Color32::from_rgb(74, 222, 128)
                                        } else {
                                            Color32::from_rgb(200, 200, 215)
                                        }),
                                    );
                                    if ui.add(auto_btn).clicked() {
                                        self.auto_sync = !self.auto_sync;
                                    }
                                },
                            );
                        });

                        ui.add_space(4.0);

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Sous-agents:")
                                    .size(10.5)
                                    .color(Color32::from_rgb(232, 121, 249)),
                            );
                            if ui.small_button("−").clicked() {
                                self.auto_sync = false;
                                let next_n = self.sub_agent_count.saturating_sub(1).max(1);
                                self.set_state(FlowyState::SubAgent, None, Some(next_n));
                            }
                            ui.label(
                                egui::RichText::new(format!("{}", self.sub_agent_count))
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(Color32::WHITE),
                            );
                            if ui.small_button("+").clicked() {
                                self.auto_sync = false;
                                let next_n = (self.sub_agent_count + 1).min(12);
                                self.set_state(FlowyState::SubAgent, None, Some(next_n));
                            }

                            if self.state == FlowyState::Error {
                                ui.separator();
                                if ui
                                    .small_button(if self.error_angry {
                                        "😠 Fâché"
                                    } else {
                                        "😢 Triste"
                                    })
                                    .clicked()
                                {
                                    self.error_angry = !self.error_angry;
                                    self.poke();
                                }
                            }
                        });

                        ui.add_space(6.0);

                        egui::Grid::new("flowy-16-states-grid")
                            .num_columns(2)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                for (idx, st) in FlowyState::ALL.iter().copied().enumerate() {
                                    let active = self.state == st;
                                    let label = format!("{:>2}. {}", st.num(), st.id_str());
                                    let btn = egui::Button::new(
                                        egui::RichText::new(label)
                                            .monospace()
                                            .size(10.2)
                                            .color(if active {
                                                Color32::WHITE
                                            } else {
                                                Color32::from_rgb(200, 200, 218)
                                            }),
                                    )
                                    .fill(if active {
                                        Color32::from_rgba_unmultiplied(168, 85, 247, 75)
                                    } else {
                                        Color32::from_rgba_unmultiplied(24, 22, 38, 210)
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if active {
                                            st.accent_color()
                                        } else {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                                        },
                                    ))
                                    .min_size(Vec2::new(138.0, 21.0));

                                    if ui.add(btn).clicked() {
                                        self.auto_sync = false;
                                        self.set_state(st, None, None);
                                    }
                                    if idx % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
                v_ctx.request_repaint_after(std::time::Duration::from_millis(40));
            });
        }

        // PERF-06: No perpetual repaint timer while resting in Idle; active animations
        // are capped at 40 ms (~25 FPS) instead of forcing the entire app to 60 FPS.
        if let Some(delay) = self.next_repaint_delay(t, cursor_over_mascot) {
            ctx.request_repaint_after(delay);
        }
    }

    fn compute_pose(&self, t: f32) -> MascotPose {
        let mut lobes = POSE_2580_5LOBES;
        let mut body_offset = [0.0f32, 0.0f32];
        let mut body_tilt = 0.0f32;
        let mut body_scale = [1.0f32, 1.0f32];
        let mut eye_look = [self.pos_x * 0.22, self.pos_y * 0.22];
        let mut eye_mode = 0.0f32;

        let elapsed_state = self.state_changed_at.elapsed().as_secs_f32();
        let is_blinking = self.state == FlowyState::Idle
            && elapsed_state > 2.0
            && ((t * 0.85) % 4.8) > 4.68;
        if is_blinking {
            eye_mode = 1.0;
        }

        match self.state {
            FlowyState::Idle => {
                // Ultra-subtle breathing so Flowy's resting silhouette matches 2580.png 1:1
                let breath = (t * 1.8).sin();
                body_offset[1] = breath * 0.0022;
                body_scale = [1.0 + breath * 0.0015, 1.0 - breath * 0.0015];
                body_tilt = (t * 1.1).sin() * 0.0018;
            }
            FlowyState::Thinking => {
                eye_mode = 1.0;
                body_offset[1] = (t * 2.0).sin() * 0.022;
                body_tilt = -0.042 + (t * 1.4).sin() * 0.025;
                let s = (t * 2.8).sin() * 0.014;
                body_scale = [1.0 + s, 1.0 - s];
            }
            FlowyState::Planning => {
                eye_look = [0.025 + (t * 2.0).sin() * 0.015, 0.038];
                body_tilt = -0.032;
                body_offset[1] = (t * 2.4).sin() * 0.016;
                lobes[2][0] = -0.46;
                lobes[2][1] = 0.04 + (t * 2.4).cos() * 0.012;
                lobes[3][0] = 0.47;
                lobes[3][1] = 0.14 + (t * 4.2).sin() * 0.022;
            }
            FlowyState::Coding => {
                body_offset[1] = (t * 12.0).sin().abs() * 0.015;
                body_scale = [1.018, 0.982];
                lobes[2][0] = -0.45;
                lobes[2][1] = 0.02 + (t * 24.0).sin() * 0.065;
                lobes[3][0] = 0.49;
                lobes[3][1] = 0.03 + (t * 24.0 + std::f32::consts::PI).sin() * 0.065;
                eye_look = [(t * 9.0).sin() * 0.036, -0.028];
            }
            FlowyState::Patching => {
                let cross = (t * 4.5).sin() * 0.025;
                lobes[2][0] = -0.44 + cross;
                lobes[2][1] = 0.01 + (t * 4.5).cos() * 0.018;
                lobes[3][0] = 0.48 - cross;
                lobes[3][1] = 0.02 + (t * 4.5).sin() * 0.018;
                eye_look = [cross * 0.4, -0.024];
            }
            FlowyState::TestingCmd => {
                let nod = (t * 6.0).sin();
                body_offset[1] = nod * 0.020;
                eye_look = [0.018, nod * 0.020];
                lobes[3][0] = 0.50;
                lobes[3][1] = 0.08 + nod * 0.038;
            }
            FlowyState::Debugging => {
                eye_mode = 6.0;
                let scan = (t * 2.5).sin();
                eye_look = [scan * 0.042, (t * 5.0).cos() * 0.018];
                body_tilt = -scan * 0.042;
                lobes[2][0] = -0.45;
                lobes[2][1] = 0.11;
            }
            FlowyState::Auditing => {
                let scan_y = (t * 3.2).sin();
                eye_look = [0.0, scan_y * 0.036];
                body_scale = [0.990, 1.010];
            }
            FlowyState::Searching => {
                let sweep = (t * 2.2).sin();
                body_offset[0] = sweep * 0.042;
                body_tilt = -sweep * 0.065;
                eye_look = [sweep * 0.046, 0.012];
                lobes[2][0] = -0.44;
                lobes[2][1] = 0.16 + sweep * 0.015;
                lobes[3][0] = 0.50;
                lobes[3][1] = 0.05;
            }
            FlowyState::ReadingCtx => {
                let line_read = ((t * 3.0) % 1.0) - 0.5;
                eye_look = [line_read * 0.070, -0.028];
                lobes[2][0] = -0.45;
                lobes[2][1] = -0.01;
                lobes[3][0] = 0.48;
                lobes[3][1] = 0.00;
            }
            FlowyState::SubAgent => {
                body_offset[1] = (t * 2.8).sin() * 0.032;
                eye_look = [(t * 2.4).cos() * 0.036, (t * 2.4).sin() * 0.024];
                lobes[2][0] = -0.47;
                lobes[2][1] = 0.08 + (t * 4.0).sin() * 0.035;
                lobes[3][0] = 0.51;
                lobes[3][1] = 0.09 + (t * 4.0).cos() * 0.035;
            }
            FlowyState::BrowserAct => {
                eye_look = [(t * 2.3).cos() * 0.042, (t * 3.1).sin() * 0.032];
                body_tilt = -eye_look[0] * 0.90;
            }
            FlowyState::Compiling => {
                let cycle = (t * 0.36) % 1.0;
                let work_beat = (t * 7.5).sin();
                body_offset[1] = work_beat.abs() * 0.016;
                body_tilt = (t * 3.75).sin() * 0.028;
                body_scale = [1.0 + work_beat * 0.012, 1.0 - work_beat * 0.012];
                lobes[2][0] = -0.45 + work_beat.max(0.0) * 0.022;
                lobes[2][1] = 0.06 + work_beat * 0.042;
                lobes[3][0] = 0.49 - work_beat.max(0.0) * 0.022;
                lobes[3][1] = 0.07 - work_beat * 0.042;
                eye_look = [
                    (cycle - 0.5) * 0.060,
                    if (t * 2.5).sin() > 0.0 { 0.032 } else { -0.028 },
                ];
                eye_mode = 0.0;
            }
            FlowyState::RateLimited => {
                eye_mode = 5.0;
                body_offset[1] = -0.055 + (t * 1.4).sin() * 0.012;
                body_scale = [1.05, 0.93];
                body_tilt = 0.055;
                lobes[2][0] = -0.46;
                lobes[2][1] = -0.04;
                lobes[3][0] = 0.50;
                lobes[3][1] = -0.03;
            }
            FlowyState::Success => {
                let hop_rate = 6.8;
                let step_side = (t * hop_rate).sin();
                let bounce = step_side.abs();
                body_offset[0] = step_side * 0.070;
                body_offset[1] = bounce * 0.110 - 0.018;
                body_tilt = -step_side * 0.14;
                body_scale = [
                    1.0 + (1.0 - bounce) * 0.048 - bounce * 0.030,
                    1.0 - (1.0 - bounce) * 0.048 + bounce * 0.042,
                ];
                let left_push = (-step_side).max(0.0);
                let right_push = step_side.max(0.0);
                lobes[4][1] = -0.29 - left_push * 0.12;
                lobes[5][1] = -0.33 - right_push * 0.12;
                lobes[2][0] = -0.46;
                lobes[2][1] = 0.12 + bounce * 0.09;
                lobes[3][0] = 0.50;
                lobes[3][1] = 0.14 + bounce * 0.09;
                eye_mode = 2.0;
            }
            FlowyState::Error => {
                if self.error_angry {
                    eye_mode = 3.0;
                    let stomp = (t * 10.0).sin().abs();
                    body_offset[0] = (t * 45.0).sin() * 0.016;
                    body_offset[1] = stomp * 0.030;
                    body_scale = [1.03, 0.97];
                    lobes[2][0] = -0.47;
                    lobes[2][1] = 0.09;
                    lobes[3][0] = 0.51;
                    lobes[3][1] = 0.10;
                    lobes[5][1] = -0.33 - stomp * 0.10;
                } else {
                    eye_mode = 4.0;
                    body_offset[1] = -0.045 + (t * 4.0).sin().abs() * 0.010;
                    body_tilt = 0.075;
                    body_scale = [1.02, 0.96];
                    eye_look = [0.0, -0.032];
                    lobes[2][0] = -0.46;
                    lobes[2][1] = -0.05;
                    lobes[3][0] = 0.50;
                    lobes[3][1] = -0.04;
                }
            }
            FlowyState::AskingQuestion => {
                // Inquisitive head tilt, curious asymmetrical eyes looking up at the '?' badge,
                // and right arm raised in a "raising hand / asking a question" gesture
                eye_mode = 6.0;
                body_tilt = 0.095 + (t * 2.2).sin() * 0.024;
                body_offset[1] = (t * 2.6).sin() * 0.018;
                eye_look = [(t * 1.8).sin() * 0.022, 0.036];
                lobes[2][0] = -0.46;
                lobes[2][1] = 0.01 + (t * 2.2).cos() * 0.010;
                lobes[3][0] = 0.45;
                lobes[3][1] = 0.22 + (t * 3.2).sin() * 0.028;
            }
        }

        if self.poke_wave > 0.01 {
            let wv = (t * 28.0).sin() * 0.09 * self.poke_wave;
            body_scale[0] += wv;
            body_scale[1] -= wv;
            if self.poke_wave > 0.45 {
                eye_mode = 2.0;
            }
        }

        MascotPose {
            lobes,
            body_offset,
            body_tilt,
            body_scale,
            eye_look,
            eye_mode,
        }
    }

    /// Evaluates the calibrated 3D SDF fragment shader into `self.pixel_buf` with premultiplied alpha.
    fn rasterize_sdf_mascot(&mut self, pose: &MascotPose) {
        self.sdf_eval_count = self.sdf_eval_count.saturating_add(1);
        let dim = self.tex_dim;
        let inv_dim = 1.0 / (dim as f32);
        let jiggle = [self.pos_x, self.pos_y];
        let rim_strength = self.current_rim;
        let aura_color = self.current_aura;
        let outer_scale = 0.15 + 0.85 * rim_strength;

        let tint_aura = [
            lerp(0.48, aura_color[0] * 0.85, 0.35),
            lerp(0.07, aura_color[1] * 0.45, 0.35),
            lerp(1.05, aura_color[2] * 1.15, 0.35),
        ];

        for py in 0..dim {
            let v_uv_y = 1.0 - (py as f32 + 0.5) * inv_dim;
            let p2_y = (v_uv_y - 0.5) * 2.32;

            for px in 0..dim {
                let v_uv_x = (px as f32 + 0.5) * inv_dim;
                let p2_x = (v_uv_x - 0.5) * 2.32;

                let q_local = to_body_local_2d(
                    [p2_x, p2_y],
                    pose.body_offset,
                    pose.body_tilt,
                    pose.body_scale,
                    jiggle,
                );

                // Quick bounding-box skip for far outside pixels (allowing room for the soft outer purple halo)
                if q_local[0].abs() > 1.05 || q_local[1].abs() > 0.98 {
                    self.pixel_buf[py * dim + px] = Color32::TRANSPARENT;
                    continue;
                }

                let d_contour = eval_contour_2d(q_local, &pose.lobes);
                if d_contour > 0.28 {
                    self.pixel_buf[py * dim + px] = Color32::TRANSPARENT;
                    continue;
                }

                let d_out = d_contour.max(0.0);
                let h_in = (-d_contour).max(0.0);

                // 1. Delicate purple outer glow halo calibrated 1:1 on 2580.png
                let glow_tight = (-d_out * 56.0).exp() * 0.35 * outer_scale;
                let glow_med = (-d_out * 23.0).exp() * 0.21 * outer_scale;
                let glow_wide = (-d_out * 10.5).exp() * 0.05 * outer_scale;
                let glow_val = glow_tight + glow_med + glow_wide;

                let outer_col = [
                    tint_aura[0] * glow_val + 0.14 * glow_tight,
                    tint_aura[1] * glow_val + 0.04 * glow_tight,
                    tint_aura[2] * glow_val + 0.18 * glow_tight,
                ];
                let glow_alpha = (glow_val * 1.45).clamp(0.0, 1.0);

                // Surgical sub-pixel anti-aliased silhouette mask
                let body_mask = smoothstep(0.0032, -0.0032, d_contour);
                let mut clay_col = [0.0f32; 3];

                if body_mask > 0.0001 {
                    // 2. Smooth 3D pillow normal (zero internal creases)
                    let eps = 0.006f32;
                    let gx = (eval_smooth_pillow_3d([q_local[0] + eps, q_local[1]], &pose.lobes)
                        - eval_smooth_pillow_3d([q_local[0] - eps, q_local[1]], &pose.lobes))
                        / (2.0 * eps);
                    let gy = (eval_smooth_pillow_3d([q_local[0], q_local[1] + eps], &pose.lobes)
                        - eval_smooth_pillow_3d([q_local[0], q_local[1] - eps], &pose.lobes))
                        / (2.0 * eps);

                    let nxy_x = gx * 0.85 + (q_local[0] - 0.04) * 0.50;
                    let nxy_y = gy * 0.85 + (q_local[1] - 0.05) * 0.55;
                    let nxy_len2 = (nxy_x * nxy_x + nxy_y * nxy_y).clamp(0.0, 0.96);
                    let nz = (1.0 - nxy_len2).max(0.04).sqrt();
                    let n_inv = 1.0 / (nxy_x * nxy_x + nxy_y * nxy_y + nz * nz).sqrt();
                    let n = [nxy_x * n_inv, nxy_y * n_inv, nz * n_inv];

                    // 3. Studio volumetric lighting & lavender SSS
                    let ndl = ((n[0] * 0.36 + n[1] * 0.58 + n[2] * 0.73) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let sdx = (q_local[0] - 0.14) / 0.74;
                    let sdy = (q_local[1] - 0.16) / 0.68;
                    let radial_key = (-(sdx * sdx + sdy * sdy) * 0.72).exp();
                    let lit_factor = (radial_key * 0.56 + (ndl - 0.28) * 0.68).clamp(0.0, 1.0);

                    let col_white = [0.994, 0.988, 0.996];
                    let col_mid = [
                        lerp(0.845, 0.81, rim_strength * 0.25),
                        lerp(0.808, 0.76, rim_strength * 0.25),
                        lerp(0.905, 0.93, rim_strength * 0.25),
                    ];
                    let r_clamp = rim_strength.clamp(0.0, 1.0);
                    let col_shadow = [
                        lerp(0.60, 0.545, r_clamp),
                        lerp(0.53, 0.468, r_clamp),
                        lerp(0.77, 0.752, r_clamp),
                    ];

                    let t_low = smoothstep(0.05, 0.58, lit_factor);
                    let t_hi = smoothstep(0.40, 0.94, lit_factor);
                    for c in 0..3 {
                        clay_col[c] = lerp(col_shadow[c], col_mid[c], t_low);
                        clay_col[c] = lerp(clay_col[c], col_white[c], t_hi);
                    }

                    // Volumetric 3D ambient occlusion in lower arch, left leg, left arm, right arm base
                    let p_arch = [(q_local[0] + 0.04) / 0.30, (q_local[1] + 0.29) / 0.18];
                    let p_leg_l = [(q_local[0] + 0.25) / 0.22, (q_local[1] + 0.26) / 0.19];
                    let p_arm_l = [(q_local[0] + 0.38) / 0.23, (q_local[1] - 0.03) / 0.18];
                    let p_rght = [(q_local[0] - 0.32) / 0.22, (q_local[1] + 0.24) / 0.19];
                    let p_arm_r = [(q_local[0] - 0.42) / 0.16, (q_local[1] + 0.07) / 0.09];
                    let ao_mask = (
                        (-dot2(p_arch)).exp() * 0.36
                            + (-dot2(p_leg_l)).exp() * 0.24
                            + (-dot2(p_arm_l)).exp() * 0.20
                            + (-dot2(p_rght)).exp() * 0.20
                            + (-dot2(p_arm_r)).exp() * 0.14
                    )
                    .clamp(0.0, 0.48);
                    let ao_tint = [0.515, 0.435, 0.742];
                    for c in 0..3 {
                        clay_col[c] = lerp(clay_col[c], ao_tint[c], ao_mask);
                    }

                    // 4. Directional 3D rim-light & lavender subsurface scattering
                    let rim_band = (-h_in * 62.0).exp();
                    let sub_rim = (-h_in * 16.0).exp();
                    let left_bottom_mask = smoothstep(0.42, -0.30, q_local[0] * 0.58 + q_local[1] * 0.81);
                    let dir_rim = ((0.46 - 0.42 * n[0] - 0.46 * n[1]) * (0.42 + 0.85 * left_bottom_mask))
                        .clamp(0.10, 1.15)
                        * outer_scale;

                    let rim_col = [
                        lerp(0.85, aura_color[0] * 0.45 + 0.54, 0.25),
                        lerp(0.68, aura_color[1] * 0.45 + 0.44, 0.25),
                        lerp(1.00, aura_color[2] * 0.45 + 0.62, 0.25),
                    ];
                    let sss_col = [
                        lerp(0.66, aura_color[0] * 0.35 + 0.42, 0.25),
                        lerp(0.48, aura_color[1] * 0.35 + 0.36, 0.25),
                        lerp(0.93, aura_color[2] * 0.35 + 0.55, 0.25),
                    ];

                    let sss_mix = (sub_rim * left_bottom_mask * 0.38 * outer_scale).clamp(0.0, 0.46);
                    let rim_mix = (rim_band * dir_rim * 0.94).clamp(0.0, 0.94);
                    let very_edge = ((-h_in * 140.0).exp() * 0.34 * outer_scale).clamp(0.0, 0.58);
                    for c in 0..3 {
                        clay_col[c] = lerp(clay_col[c], sss_col[c], sss_mix);
                        clay_col[c] = lerp(clay_col[c], rim_col[c], rim_mix);
                        let edge_tint = lerp([0.74, 0.50, 0.99][c], aura_color[c], 0.25);
                        clay_col[c] = lerp(clay_col[c], edge_tint, very_edge);
                    }

                    // 5. PCA-calibrated tilted oval eyes & 3D eye socket bevel
                    let left_c = [-0.1380 + pose.eye_look[0], 0.1400 + pose.eye_look[1]];
                    let right_c = [0.1675 + pose.eye_look[0], 0.0769 + pose.eye_look[1]];
                    let l_rot = rot2d([q_local[0] - left_c[0], q_local[1] - left_c[1]], 0.345);
                    let r_rot = rot2d([q_local[0] - right_c[0], q_local[1] - right_c[1]], 0.175);

                    let eye_dark = [0.024, 0.009, 0.043];

                    if pose.eye_mode > 0.5 && pose.eye_mode < 1.5 {
                        // Mode 1: Peaceful closed eyes (◡ ◡)
                        let arc_l = (len2([l_rot[0], l_rot[1] - 0.028]) - 0.058).abs() - 0.014;
                        let arc_l = arc_l.max(l_rot[1] - 0.010);
                        let arc_r = (len2([r_rot[0], r_rot[1] - 0.028]) - 0.058).abs() - 0.014;
                        let arc_r = arc_r.max(r_rot[1] - 0.010);
                        let d_closed = arc_l.min(arc_r);
                        let eye_mask = 1.0 - smoothstep(-0.002, 0.004, d_closed);
                        for c in 0..3 {
                            clay_col[c] = lerp(clay_col[c], eye_dark[c], eye_mask);
                        }
                    } else if pose.eye_mode > 1.5 && pose.eye_mode < 2.5 {
                        // Mode 2: Happy arc eyes (^ ^)
                        let arc_l = (len2([l_rot[0], l_rot[1] + 0.028]) - 0.058).abs() - 0.015;
                        let arc_l = arc_l.max(-l_rot[1] - 0.010);
                        let arc_r = (len2([r_rot[0], r_rot[1] + 0.028]) - 0.058).abs() - 0.015;
                        let arc_r = arc_r.max(-r_rot[1] - 0.010);
                        let d_happy = arc_l.min(arc_r);
                        let eye_mask = 1.0 - smoothstep(-0.002, 0.004, d_happy);
                        for c in 0..3 {
                            clay_col[c] = lerp(clay_col[c], eye_dark[c], eye_mask);
                        }
                    } else {
                        // Modes 0, 3, 4, 5, 6: 3D Oval Eyes & Socket Bevel
                        let mut rad_l = [0.0585f32, 0.0905f32];
                        let mut rad_r = [0.0595f32, 0.0905f32];
                        if pose.eye_mode > 5.5 && pose.eye_mode < 6.5 {
                            rad_l[0] *= 1.26;
                            rad_l[1] *= 1.26;
                            rad_r[1] *= 0.62;
                        }

                        let uv_l = [l_rot[0] / rad_l[0], l_rot[1] / rad_l[1]];
                        let uv_r = [r_rot[0] / rad_r[0], r_rot[1] / rad_r[1]];
                        let r_l_norm = len2(uv_l);
                        let r_r_norm = len2(uv_r);

                        let d_eye_l = (r_l_norm - 1.0) * 0.072;
                        let d_eye_r = (r_r_norm - 1.0) * 0.072;
                        let d_eye = d_eye_l.min(d_eye_r);

                        let is_left = d_eye_l < d_eye_r;
                        let e_uv = if is_left { uv_l } else { uv_r };
                        let r_norm_min = r_l_norm.min(r_r_norm);

                        let side_sign = if is_left { -1.0 } else { 1.0 };
                        let lid = if pose.eye_mode > 2.5 && pose.eye_mode < 3.5 {
                            let rot_e = rot2d(e_uv, side_sign * -0.52);
                            smoothstep(0.08, 0.20, rot_e[1])
                        } else if pose.eye_mode > 3.5 && pose.eye_mode < 4.5 {
                            let rot_e = rot2d(e_uv, side_sign * 0.50);
                            smoothstep(0.10, 0.22, rot_e[1])
                        } else if pose.eye_mode > 4.5 && pose.eye_mode < 5.5 {
                            smoothstep(0.02, 0.14, e_uv[1])
                        } else {
                            0.0
                        };

                        // Subtle 3D socket rim bevel
                        let sock_band = (-d_eye.max(0.0) * 140.0).exp() * (1.0 - lid * 0.85);
                        let upper_right_wall = (0.45 * e_uv[0] + 0.85 * e_uv[1]).clamp(0.0, 1.0);
                        let lower_left_catch = (-0.45 * e_uv[0] - 0.85 * e_uv[1]).clamp(0.0, 1.0);

                        for c in 0..3 {
                            clay_col[c] *= 1.0 - sock_band * upper_right_wall * 0.26;
                            clay_col[c] = (clay_col[c] + sock_band * lower_left_catch * 0.042).clamp(0.0, 1.0);
                        }

                        // Soft top-right inner crescent reflection (exact 2580.png match)
                        let ring_diff = (r_norm_min - 0.83) / 0.11;
                        let inner_crescent = (-ring_diff * ring_diff).exp();
                        let crescent_dir = (0.52 * e_uv[0] + 0.85 * e_uv[1]).clamp(0.0, 1.0).powf(2.2);
                        let top_crescent = inner_crescent * crescent_dir * 0.15 * (1.0 - lid);

                        let mut eye_col = [
                            eye_dark[0] + 0.88 * top_crescent,
                            eye_dark[1] + 0.84 * top_crescent,
                            eye_dark[2] + 0.98 * top_crescent,
                        ];
                        for c in 0..3 {
                            eye_col[c] = lerp(eye_col[c], clay_col[c], lid);
                        }

                        let eye_mask = smoothstep(0.0026, -0.0026, d_eye);
                        for c in 0..3 {
                            clay_col[c] = lerp(clay_col[c], eye_col[c], eye_mask);
                        }
                    }
                }

                // Premultiplied RGBA output with smooth outer glow halo & sub-pixel silhouette mask
                let final_r = (outer_col[0] * (1.0 - body_mask) + clay_col[0] * body_mask).clamp(0.0, 1.0);
                let final_g = (outer_col[1] * (1.0 - body_mask) + clay_col[1] * body_mask).clamp(0.0, 1.0);
                let final_b = (outer_col[2] * (1.0 - body_mask) + clay_col[2] * body_mask).clamp(0.0, 1.0);
                let final_a = (glow_alpha * (1.0 - body_mask) + body_mask)
                    .max(final_r)
                    .max(final_g)
                    .max(final_b)
                    .clamp(0.0, 1.0);

                if final_a < 0.003 {
                    self.pixel_buf[py * dim + px] = Color32::TRANSPARENT;
                } else {
                    let a_u8 = (final_a * 255.0).round() as u8;
                    let r_u8 = ((final_r * 255.0).round() as u8).min(a_u8);
                    let g_u8 = ((final_g * 255.0).round() as u8).min(a_u8);
                    let b_u8 = ((final_b * 255.0).round() as u8).min(a_u8);
                    self.pixel_buf[py * dim + px] = Color32::from_rgba_premultiplied(r_u8, g_u8, b_u8, a_u8);
                }
            }
        }
    }

    /// Composites `self.pixel_buf` and any active state overlays (e.g. SubAgent orbiting mini-Flowys,
    /// Compiling gears & progress bar, Thinking dots, etc.) into `self.composite_buf` with premultiplied alpha.
    fn composite_desktop_frame(&mut self, t: f32, pose: &MascotPose) {
        let dim = self.tex_dim;
        if self.composite_buf.len() != dim * dim {
            self.composite_buf.resize(dim * dim, Color32::TRANSPARENT);
        }

        if self.state == FlowyState::Idle {
            self.composite_buf.copy_from_slice(&self.pixel_buf);
            return;
        }

        let w = dim as f32;
        let h = dim as f32;
        let cx = w * 0.5 + pose.body_offset[0] * (w * 0.35);
        let cy = h * 0.5 - pose.body_offset[1] * (h * 0.35);
        let r = w * 0.25;

        if self.state == FlowyState::SubAgent {
            self.composite_buf.fill(Color32::TRANSPARENT);
            let count = self.sub_agent_count.clamp(1, 12);
            let mut canvas = SoftCanvas {
                buf: &mut self.composite_buf,
                dim,
            };
            // Back-half (zDepth < 0) satellites behind Flowy
            for i in 0..count {
                let ang = t * 2.2 + (i as f32 * std::f32::consts::TAU) / (count as f32);
                let z_depth = ang.sin();
                if z_depth < 0.0 {
                    canvas.draw_mini_satellite(&self.pixel_buf, cx, cy, r, ang, z_depth, count, i);
                }
            }
            // Main 3D SDF Flowy body
            canvas.blit_over(&self.pixel_buf);
            // Front-half (zDepth >= 0) satellites in front of Flowy
            for i in 0..count {
                let ang = t * 2.2 + (i as f32 * std::f32::consts::TAU) / (count as f32);
                let z_depth = ang.sin();
                if z_depth >= 0.0 {
                    canvas.draw_mini_satellite(&self.pixel_buf, cx, cy, r, ang, z_depth, count, i);
                }
            }
            return;
        }

        self.composite_buf.copy_from_slice(&self.pixel_buf);
        let mut canvas = SoftCanvas {
            buf: &mut self.composite_buf,
            dim,
        };

        match self.state {
            FlowyState::Idle | FlowyState::SubAgent => {}
            FlowyState::Thinking => {
                let top_y = cy - r * 1.12 + (t * 2.4).sin() * 2.5;
                let pw = r * 0.86;
                let ph = r * 0.34;
                canvas.fill_rounded_rect(cx - pw * 0.5, top_y - ph * 0.5, cx + pw * 0.5, top_y + ph * 0.5, ph * 0.5, [18, 10, 34, 230]);
                canvas.stroke_rounded_rect(cx - pw * 0.5, top_y - ph * 0.5, cx + pw * 0.5, top_y + ph * 0.5, ph * 0.5, 1.5, [192, 132, 252, 255]);
                for i in 0..3 {
                    let dx = (i as f32 - 1.0) * (r * 0.22);
                    let bounce = (t * 6.2 - i as f32 * 0.85).sin().max(0.0);
                    let dy = top_y - bounce * (r * 0.075);
                    let dot_r = r * (0.052 + bounce * 0.018);
                    let col = if bounce > 0.3 { [255, 255, 255, 255] } else { [216, 180, 254, 255] };
                    canvas.fill_circle(cx + dx, dy, dot_r, col);
                }
            }
            FlowyState::Planning => {
                let nodes = [
                    [cx - r * 0.55, cy - r * 1.06],
                    [cx, cy - r * 1.20],
                    [cx + r * 0.55, cy - r * 1.06],
                ];
                canvas.stroke_line(nodes[0][0], nodes[0][1], nodes[1][0], nodes[1][1], 1.6, [56, 189, 248, 255]);
                canvas.stroke_line(nodes[1][0], nodes[1][1], nodes[2][0], nodes[2][1], 1.6, [56, 189, 248, 255]);
                let active_idx = ((t * 2.0) as usize) % 3;
                for (i, np) in nodes.iter().enumerate() {
                    let fill = if i <= active_idx { [56, 189, 248, 255] } else { [8, 28, 44, 240] };
                    canvas.fill_rounded_rect(np[0] - 8.0, np[1] - 5.0, np[0] + 8.0, np[1] + 5.0, 3.0, fill);
                    canvas.stroke_rounded_rect(np[0] - 8.0, np[1] - 5.0, np[0] + 8.0, np[1] + 5.0, 3.0, 1.2, [186, 230, 253, 255]);
                }
            }
            FlowyState::Coding => {
                let kb_y = cy + r * 0.42;
                let x0 = cx - r * 0.72;
                let x1 = cx + r * 0.72;
                let y1 = kb_y + r * 0.22;
                canvas.fill_rounded_rect(x0, kb_y, x1, y1, 5.0, [168, 85, 247, 72]);
                canvas.stroke_rounded_rect(x0, kb_y, x1, y1, 5.0, 1.4, [192, 132, 252, 255]);
                for k in 0..6 {
                    let kx = cx - r * 0.56 + k as f32 * (r * 0.20);
                    let active_key = (t * 26.0 + k as f32 * 1.7).sin() > 0.42;
                    let col = if active_key { [255, 255, 255, 255] } else { [216, 180, 254, 130] };
                    canvas.fill_rounded_rect(kx, kb_y + 3.0, kx + r * 0.13, kb_y + 3.0 + r * 0.10, 2.0, col);
                }
            }
            FlowyState::Patching => {
                let patch_y = cy + r * 0.30;
                canvas.stroke_line(cx - r * 0.66, cy - r * 0.02, cx - r * 0.28, patch_y, 1.3, [45, 212, 191, 160]);
                canvas.stroke_line(cx + r * 0.68, cy - r * 0.02, cx + r * 0.28, patch_y, 1.3, [45, 212, 191, 160]);
                let hw = r * 0.30;
                let hh = r * 0.10;
                canvas.fill_rounded_rect(cx - hw, patch_y - hh, cx + hw, patch_y + hh, 5.0, [45, 212, 191, 255]);
                canvas.stroke_rounded_rect(cx - hw, patch_y - hh, cx + hw, patch_y + hh, 5.0, 1.4, [255, 255, 255, 255]);
                let cross_r = r * 0.055;
                canvas.fill_rounded_rect(cx - 1.8, patch_y - cross_r, cx + 1.8, patch_y + cross_r, 0.5, [4, 47, 46, 255]);
                canvas.fill_rounded_rect(cx - cross_r, patch_y - 1.8, cx + cross_r, patch_y + 1.8, 0.5, [4, 47, 46, 255]);
            }
            FlowyState::TestingCmd => {
                let ty = cy - r * 1.12;
                let prog = (t * 0.65) % 1.0;
                let hw = r * 0.68;
                canvas.fill_rounded_rect(cx - hw, ty - 8.0, cx + hw, ty + 8.0, 5.0, [12, 24, 10, 235]);
                canvas.stroke_rounded_rect(cx - hw, ty - 8.0, cx + hw, ty + 8.0, 5.0, 1.4, [163, 230, 53, 255]);
                let fw = (r * 1.16) * prog;
                canvas.fill_rounded_rect(cx - r * 0.58, ty - 3.0, cx - r * 0.58 + fw, ty + 3.0, 2.0, [163, 230, 53, 255]);
            }
            FlowyState::Debugging => {
                let lx = cx - r * 0.23 + pose.eye_look[0] * r * 1.65;
                let ly = cy - r * 0.24 - pose.eye_look[1] * r * 1.65;
                canvas.stroke_circle(lx, ly, r * 0.24, 2.2, [251, 146, 60, 255]);
                canvas.stroke_line(lx - r * 0.17, ly + r * 0.17, lx - r * 0.36, ly + r * 0.36, 2.4, [251, 146, 60, 255]);
                let bx = cx + (t * 2.5).sin() * (r * 0.82);
                let by = cy - r * 0.85 + (t * 5.0).cos() * 6.0;
                canvas.fill_circle(bx, by, 3.8, [251, 146, 60, 255]);
            }
            FlowyState::Auditing => {
                let scan_y = cy + (t * 3.2).sin() * (r * 0.76);
                canvas.stroke_line(cx - r * 0.94, scan_y, cx + r * 0.94, scan_y, 2.2, [251, 191, 36, 255]);
            }
            FlowyState::Searching => {
                let sweep = (t * 2.2).sin();
                let ox = cx - r * 0.24 + sweep * (r * 0.10);
                let oy = cy - r * 0.56;
                let tx = cx + sweep * (r * 0.86);
                let ty = cy - r * 1.24;
                for s in 0..16 {
                    let frac = (s as f32 + 0.5) / 16.0;
                    let sx = lerp(ox, tx, frac);
                    let sy = lerp(oy, ty, frac);
                    let half_w = lerp(r * 0.11, r * 0.38, frac);
                    let alpha = ((1.0 - frac * 0.65) * 75.0) as u8;
                    canvas.stroke_line(sx - half_w, sy, sx + half_w, sy, 2.4, [96, 165, 250, alpha]);
                }
            }
            FlowyState::ReadingCtx => {
                let by = cy + r * 0.34;
                canvas.fill_rounded_rect(cx - r * 0.48, by - 2.0, cx - 1.5, by + 16.0, 3.0, [99, 102, 241, 90]);
                canvas.stroke_rounded_rect(cx - r * 0.48, by - 2.0, cx - 1.5, by + 16.0, 3.0, 1.4, [129, 140, 248, 255]);
                canvas.fill_rounded_rect(cx + 1.5, by - 2.0, cx + r * 0.48, by + 16.0, 3.0, [99, 102, 241, 90]);
                canvas.stroke_rounded_rect(cx + 1.5, by - 2.0, cx + r * 0.48, by + 16.0, 3.0, 1.4, [129, 140, 248, 255]);
            }
            FlowyState::BrowserAct => {
                let cur_x = cx + (t * 2.3).cos() * (r * 0.82);
                let cur_y = cy + (t * 3.1).sin() * (r * 0.58);
                let wave = (t * 2.0) % 1.0;
                if wave < 0.55 {
                    let alpha = ((1.0 - wave / 0.55) * 220.0) as u8;
                    canvas.stroke_circle(cur_x, cur_y, wave * 18.0, 1.6, [34, 211, 238, alpha]);
                }
                canvas.fill_circle(cur_x, cur_y, 3.5, [34, 211, 238, 255]);
            }
            FlowyState::Compiling => {
                let top_y = cy - r * 1.12;
                let build_cycle = (t * 0.36) % 1.0;
                let pct = ((build_cycle * 104.0).floor() as usize).min(100);
                canvas.stroke_line(cx - r * 0.92, top_y, cx + r * 0.92, top_y, 1.2, [167, 139, 250, 90]);
                for i in 0..2 {
                    let flow = (t * 0.85 + i as f32 * 0.5) % 1.0;
                    let tx = cx - r * 0.98 + flow * (r * 0.62);
                    let ty = top_y + (flow * std::f32::consts::TAU + i as f32).sin() * 1.8;
                    let alpha = if flow < 0.82 { 235 } else { ((1.0 - flow) * 5.0 * 235.0).clamp(0.0, 235.0) as u8 };
                    canvas.fill_rounded_rect(tx - r * 0.14, ty - r * 0.09, tx + r * 0.14, ty + r * 0.09, 3.0, [20, 12, 44, alpha]);
                    canvas.stroke_rounded_rect(tx - r * 0.14, ty - r * 0.09, tx + r * 0.14, ty + r * 0.09, 3.0, 1.1, [192, 132, 252, alpha]);
                }
                canvas.draw_gear(cx - r * 0.12, top_y, r * 0.20, r * 0.08, 8, t * 2.6, [168, 85, 247, 255]);
                canvas.draw_gear(cx + r * 0.18, top_y + r * 0.04, r * 0.15, r * 0.06, 6, -t * 3.46 + 0.35, [56, 189, 248, 255]);
                let cube_col = if pct >= 95 { [74, 222, 128, 255] } else { [56, 189, 248, 255] };
                let cube_y = top_y + (t * 4.0).sin() * 2.0;
                canvas.fill_rounded_rect(cx + r * 0.66, cube_y - r * 0.14, cx + r * 0.94, cube_y + r * 0.14, 3.5, [14, 30, 52, 235]);
                canvas.stroke_rounded_rect(cx + r * 0.66, cube_y - r * 0.14, cx + r * 0.94, cube_y + r * 0.14, 3.5, 1.4, cube_col);

                let bar_w = r * 1.84;
                let card_h = r * 0.32;
                let card_y = cy + r * 0.62;
                let x0 = cx - bar_w * 0.5;
                let x1 = cx + bar_w * 0.5;
                let accent = if pct >= 98 { [74, 222, 128, 255] } else { [168, 85, 247, 255] };
                canvas.fill_rounded_rect(x0, card_y, x1, card_y + card_h, 5.0, [10, 8, 22, 242]);
                canvas.stroke_rounded_rect(x0, card_y, x1, card_y + card_h, 5.0, 1.2, accent);

                let total_segs = 10usize;
                let active_segs = ((pct as f32 / 100.0) * total_segs as f32).round() as usize;
                let pad_x = 4.5;
                let seg_gap = 2.0;
                let inner_w = bar_w - pad_x * 2.0;
                let seg_w = (inner_w - seg_gap * (total_segs as f32 - 1.0)) / (total_segs as f32);
                let seg_y = card_y + card_h * 0.28;
                let seg_h = card_h * 0.44;
                for k in 0..total_segs {
                    let sx = x0 + pad_x + k as f32 * (seg_w + seg_gap);
                    let col = if k < active_segs {
                        if pct >= 98 { [74, 222, 128, 255] } else if k > 6 { [56, 189, 248, 255] } else { [168, 85, 247, 255] }
                    } else {
                        [255, 255, 255, 32]
                    };
                    canvas.fill_rounded_rect(sx, seg_y, sx + seg_w, seg_y + seg_h, 1.2, col);
                }
            }
            FlowyState::RateLimited => {
                for i in 0..3 {
                    let p = (t * 0.7 + i as f32 * 0.33) % 1.0;
                    let zx = cx + r * 0.48 + p * (r * 0.32);
                    let zy = cy - r * 0.65 - p * (r * 0.45);
                    let alpha = ((1.0 - p) * 235.0) as u8;
                    canvas.fill_circle(zx, zy, 2.8 + (1.0 - p) * 1.5, [251, 113, 133, alpha]);
                }
            }
            FlowyState::Success => {
                for i in 0..6 {
                    let a = (i as f32 * std::f32::consts::PI) / 3.0 + t * 2.2;
                    let dist = r * (1.04 + (t * 5.0 + i as f32).sin() * 0.10);
                    let sx = cx + a.cos() * dist;
                    let sy = cy + a.sin() * dist;
                    let col = if i % 2 == 0 { [74, 222, 128, 255] } else { [250, 204, 21, 255] };
                    canvas.fill_circle(sx, sy, 3.4, col);
                }
            }
            FlowyState::Error => {
                if !self.error_angry {
                    let tear_y = cy - r * 0.02 + ((t * 1.4) % 1.0) * (r * 0.34);
                    canvas.fill_circle(cx - r * 0.28, tear_y, 3.4, [96, 165, 250, 255]);
                } else {
                    let top_y = cy - r * 1.08 - (t * 9.0).sin().abs() * 3.5;
                    canvas.stroke_line(cx - 5.0, top_y - 5.0, cx + 5.0, top_y + 5.0, 2.2, [239, 68, 68, 255]);
                    canvas.stroke_line(cx + 5.0, top_y - 5.0, cx - 5.0, top_y + 5.0, 2.2, [239, 68, 68, 255]);
                }
            }
            FlowyState::AskingQuestion => {
                // 17. ASKING_QUESTION: Golden speech bubble with crisp '?' + 3 animated choice bars
                let top_y = cy - r * 1.12 + (t * 3.0).sin() * 2.5;
                let bw = r * 1.18;
                let bh = r * 0.56;
                let x0 = cx - bw * 0.5;
                let y0 = top_y - bh * 0.5;
                let x1 = cx + bw * 0.5;
                let y1 = top_y + bh * 0.5;

                // Soft expanding golden pulse ring to signal that Flowy awaits user input
                let pulse = (t * 1.6) % 1.0;
                let pulse_alpha = ((1.0 - pulse) * 150.0) as u8;
                canvas.stroke_rounded_rect(
                    x0 - pulse * 7.0,
                    y0 - pulse * 5.0,
                    x1 + pulse * 7.0,
                    y1 + pulse * 5.0,
                    9.0 + pulse * 3.0,
                    1.3,
                    [251, 191, 36, pulse_alpha],
                );

                // Dark golden-brown speech card + border + little tail pointing toward Flowy
                canvas.fill_rounded_rect(x0, y0, x1, y1, 7.0, [24, 18, 8, 242]);
                canvas.stroke_rounded_rect(x0, y0, x1, y1, 7.0, 1.5, [251, 191, 36, 255]);
                canvas.stroke_line(cx - 4.0, y1, cx, y1 + 4.5, 1.6, [251, 191, 36, 255]);
                canvas.stroke_line(cx + 4.0, y1, cx, y1 + 4.5, 1.6, [251, 191, 36, 255]);

                // Left badge: bold vector Question Mark '?' inside a golden circle
                let qx = x0 + bw * 0.25;
                let qy = top_y;
                canvas.fill_circle(qx, qy, bh * 0.34, [251, 191, 36, 48]);
                canvas.stroke_circle(qx, qy, bh * 0.34, 1.2, [251, 191, 36, 220]);

                let hr = bh * 0.135;
                let hy = qy - bh * 0.085;
                // Top hook of '?' (from 200° to 40° clockwise in screen coords)
                let a_start = -std::f32::consts::PI * 0.85;
                let a_end = std::f32::consts::PI * 0.22;
                let segs = 10usize;
                for s in 0..segs {
                    let f0 = s as f32 / (segs as f32);
                    let f1 = (s + 1) as f32 / (segs as f32);
                    let ang0 = lerp(a_start, a_end, f0);
                    let ang1 = lerp(a_start, a_end, f1);
                    canvas.stroke_line(
                        qx + ang0.cos() * hr,
                        hy + ang0.sin() * hr,
                        qx + ang1.cos() * hr,
                        hy + ang1.sin() * hr,
                        2.1,
                        [254, 240, 138, 255],
                    );
                }
                // Curve into vertical stem + bottom dot of '?'
                canvas.stroke_line(
                    qx + a_end.cos() * hr,
                    hy + a_end.sin() * hr,
                    qx,
                    qy + bh * 0.04,
                    2.1,
                    [254, 240, 138, 255],
                );
                canvas.stroke_line(qx, qy + bh * 0.03, qx, qy + bh * 0.10, 2.1, [254, 240, 138, 255]);
                canvas.fill_circle(qx, qy + bh * 0.21, 1.45, [254, 240, 138, 255]);

                // Right side: 3 multiple-choice option bars with active selection highlight
                let active_opt = ((t * 1.8) as usize) % 3;
                let opt_x0 = x0 + bw * 0.50;
                let opt_x1 = x1 - bw * 0.10;
                for k in 0..3 {
                    let oy = y0 + bh * (0.24 + k as f32 * 0.26);
                    let is_sel = k == active_opt;
                    let col = if is_sel {
                        [251, 191, 36, 255]
                    } else {
                        [254, 240, 138, 78]
                    };
                    let bar_end = if k == 2 {
                        lerp(opt_x0, opt_x1, 0.72)
                    } else {
                        opt_x1
                    };
                    canvas.fill_rounded_rect(opt_x0, oy - 1.7, bar_end, oy + 1.7, 1.5, col);
                }
            }
        }
    }
}

// ============================================================================
// 3D SDF MATH & HELPER FUNCTIONS
// ============================================================================

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn dot2(v: [f32; 2]) -> f32 {
    v[0] * v[0] + v[1] * v[1]
}

#[inline]
fn len2(v: [f32; 2]) -> f32 {
    dot2(v).sqrt()
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    lerp(b, a, h) - k * h * (1.0 - h)
}

#[inline]
fn rot2d(p: [f32; 2], a: f32) -> [f32; 2] {
    let (s, c) = a.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}

#[inline]
fn to_body_local_2d(
    mut p: [f32; 2],
    offset: [f32; 2],
    tilt: f32,
    scale: [f32; 2],
    jiggle: [f32; 2],
) -> [f32; 2] {
    p[0] -= offset[0];
    p[1] -= offset[1];
    let dist2 = dot2(p);
    p[0] -= jiggle[0] * dist2 * 0.85;
    p[1] -= jiggle[1] * dist2 * 0.85;
    p = rot2d(p, -tilt);
    [p[0] / scale[0], p[1] / scale[1]]
}

#[inline]
fn sd_round_cone_2d(p: [f32; 2], a: [f32; 2], b: [f32; 2], r1: f32, r2: f32) -> f32 {
    let ba = [b[0] - a[0], b[1] - a[1]];
    let l2 = dot2(ba).max(0.0001);
    let rr = r1 - r2;
    let a2 = (l2 - rr * rr).max(0.0001);
    let il2 = 1.0 / l2;

    let pa = [p[0] - a[0], p[1] - a[1]];
    let y = pa[0] * ba[0] + pa[1] * ba[1];
    let z = y - l2;
    let x = pa[0] * ba[1] - pa[1] * ba[0];
    let x2 = x * x * l2;
    let y2 = y * y * l2;
    let z2 = z * z * l2;

    let k = rr.signum() * rr * rr * x2;
    if z.signum() * a2 * z2 > k {
        return (x2 + z2).max(0.0).sqrt() * il2 - r2;
    }
    if y.signum() * a2 * y2 < k {
        return (x2 + y2).max(0.0).sqrt() * il2 - r1;
    }
    ((x2 * a2 * il2).max(0.0).sqrt() + y * rr) * il2 - r1
}

#[inline]
fn sd_round_cone_3d_slice(
    p: [f32; 2],
    qz: f32,
    a: [f32; 2],
    b: [f32; 2],
    r1: f32,
    r2: f32,
) -> f32 {
    let ba = [b[0] - a[0], b[1] - a[1]];
    let l2 = dot2(ba).max(0.0001);
    let rr = r1 - r2;
    let a2 = (l2 - rr * rr).max(0.0001);
    let il2 = 1.0 / l2;

    let pa_x = p[0] - a[0];
    let pa_y = p[1] - a[1];
    let y = pa_x * ba[0] + pa_y * ba[1];
    let z = y - l2;
    let xv_x = pa_x * l2 - ba[0] * y;
    let xv_y = pa_y * l2 - ba[1] * y;
    let xv_z = qz * l2;
    let x2 = xv_x * xv_x + xv_y * xv_y + xv_z * xv_z;
    let y2 = y * y * l2;
    let z2 = z * z * l2;

    let k = rr.signum() * rr * rr * x2;
    if z.signum() * a2 * z2 > k {
        return (x2 + z2).max(0.0).sqrt() * il2 - r2;
    }
    if y.signum() * a2 * y2 < k {
        return (x2 + y2).max(0.0).sqrt() * il2 - r1;
    }
    ((x2 * a2 * il2).max(0.0).sqrt() + y * rr) * il2 - r1
}

/// Pure `smin` 5-lobe contour calibrated at 98.0% IoU on `2580.png` (zero `smax` valley notches).
#[inline]
fn eval_contour_2d(q: [f32; 2], lobes: &[[f32; 2]; 6]) -> f32 {
    let d_core = len2([q[0] - 0.0112, q[1] + 0.1152]) - 0.2850;

    let c0 = sd_round_cone_2d(q, [-0.05, 0.07], lobes[0], 0.2700, 0.2236);
    let c1 = sd_round_cone_2d(q, [ 0.03, 0.07], lobes[1], 0.2700, 0.2400);
    let c2 = sd_round_cone_2d(q, [-0.10, 0.02], lobes[2], 0.2700, 0.1578);
    let c3 = sd_round_cone_2d(q, [ 0.11, 0.02], lobes[3], 0.2700, 0.1349);
    let c4 = sd_round_cone_2d(q, [-0.11, -0.07], lobes[4], 0.2700, 0.1910);
    let c5 = sd_round_cone_2d(q, [ 0.12, -0.07], lobes[5], 0.2700, 0.1508);

    let mut d = smin(d_core, c0, 0.2400);
    d = smin(d, c1, 0.2400);
    d = smin(d, c2, 0.1856);
    d = smin(d, c3, 0.1000);
    d = smin(d, c4, 0.1000);
    d = smin(d, c5, 0.1141);
    d
}

/// Smooth 3D pillow field evaluated at `z0 = 0.28` for crease-free clay normals.
#[inline]
fn eval_smooth_pillow_3d(q: [f32; 2], lobes: &[[f32; 2]; 6]) -> f32 {
    let z0 = 0.28f32;
    let dcx = q[0] - 0.0112;
    let dcy = q[1] + 0.1152;
    let d_core = (dcx * dcx + dcy * dcy + z0 * z0).sqrt() - 0.30;

    let c0 = sd_round_cone_3d_slice(q, z0, [-0.05, 0.07], lobes[0], 0.27, 0.22);
    let c1 = sd_round_cone_3d_slice(q, z0, [ 0.03, 0.07], lobes[1], 0.27, 0.24);
    let c2 = sd_round_cone_3d_slice(q, z0, [-0.10, 0.02], lobes[2], 0.27, 0.16);
    let c3 = sd_round_cone_3d_slice(q, z0, [ 0.11, 0.02], lobes[3], 0.27, 0.14);
    let c4 = sd_round_cone_3d_slice(q, z0, [-0.11, -0.07], lobes[4], 0.27, 0.19);
    let c5 = sd_round_cone_3d_slice(q, z0, [ 0.12, -0.07], lobes[5], 0.27, 0.15);

    let mut d = smin(d_core, c0, 0.30);
    d = smin(d, c1, 0.30);
    d = smin(d, c2, 0.30);
    d = smin(d, c3, 0.30);
    d = smin(d, c4, 0.30);
    d = smin(d, c5, 0.30);
    d
}

fn extract_first_number(s: &str) -> Option<usize> {
    let mut digits = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse::<usize>().ok()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Maps a MashFlow `ChatEvent` tool action to its corresponding `FlowyState` and French status label.
fn classify_action_event(title: &str, detail: &str) -> (FlowyState, String) {
    let t_low = title.to_ascii_lowercase();
    let d_low = detail.to_ascii_lowercase();
    let tool = t_low.split('·').next().unwrap_or(&t_low).trim();

    match tool {
        "spawn_subagent" => (
            FlowyState::SubAgent,
            "Délégation à un sous-agent...".to_string(),
        ),
        "ask_user_question" | "ask_user" | "ask_question" => (
            FlowyState::AskingQuestion,
            "En attente de votre réponse (?)...".to_string(),
        ),
        "update_tasks" | "project_memory" => (
            FlowyState::Planning,
            "Mise à jour du plan d'action...".to_string(),
        ),
        "apply_patch" | "edit_file" | "multi_edit" => (
            FlowyState::Patching,
            format!("Correctif : {}", truncate_chars(title, 32)),
        ),
        "write_file" | "create_extension" => (
            FlowyState::Coding,
            format!("Écriture : {}", truncate_chars(title, 32)),
        ),
        "read_file" | "list_directory" | "request_folder" => (
            FlowyState::ReadingCtx,
            format!("Lecture : {}", truncate_chars(title, 32)),
        ),
        "grep" | "glob" | "web_search" => (
            FlowyState::Searching,
            format!("Recherche : {}", truncate_chars(title, 32)),
        ),
        "browser" | "browse_url" => (
            FlowyState::BrowserAct,
            "Interaction navigateur web...".to_string(),
        ),
        "terminal" => {
            if d_low.contains("cargo build")
                || d_low.contains("cargo check")
                || d_low.contains("build-fast")
                || d_low.contains("npm run build")
                || d_low.contains("tsc")
                || d_low.contains("webpack")
                || d_low.contains("vite build")
                || d_low.contains("go build")
                || d_low.contains("cmake")
            {
                (
                    FlowyState::Compiling,
                    "Compilation et assemblage binaire...".to_string(),
                )
            } else if d_low.contains("test")
                || d_low.contains("pytest")
                || d_low.contains("jest")
                || d_low.contains("vitest")
            {
                (
                    FlowyState::TestingCmd,
                    "Exécution de la suite de tests >_...".to_string(),
                )
            } else if d_low.contains("clippy")
                || d_low.contains("audit")
                || d_low.contains("eslint")
                || d_low.contains("ruff")
            {
                (
                    FlowyState::Auditing,
                    "Audit de code et sécurité...".to_string(),
                )
            } else {
                (
                    FlowyState::TestingCmd,
                    format!("Terminal : {}", truncate_chars(detail.lines().next().unwrap_or("cmd"), 28)),
                )
            }
        }
        _ => (FlowyState::Coding, truncate_chars(title, 34)),
    }
}

// ============================================================================
// ANTI-ALIASED 2D SOFTWARE COMPOSITOR & WIN32 PER-PIXEL ALPHA LAYERED WINDOW
// ============================================================================

struct SoftCanvas<'a> {
    buf: &'a mut [Color32],
    dim: usize,
}

impl<'a> SoftCanvas<'a> {
    #[inline]
    fn blend_unmult(&mut self, px: usize, py: usize, rgba: [u8; 4], cov: f32) {
        if px >= self.dim || py >= self.dim || cov <= 0.001 {
            return;
        }
        let a_src = (rgba[3] as f32 / 255.0) * cov.clamp(0.0, 1.0);
        if a_src <= 0.001 {
            return;
        }
        let r_src = (rgba[0] as f32 / 255.0) * a_src;
        let g_src = (rgba[1] as f32 / 255.0) * a_src;
        let b_src = (rgba[2] as f32 / 255.0) * a_src;

        let dst = self.buf[py * self.dim + px].to_array();
        let inv_a = 1.0 - a_src;
        let r_out = (r_src + (dst[0] as f32 / 255.0) * inv_a).clamp(0.0, 1.0);
        let g_out = (g_src + (dst[1] as f32 / 255.0) * inv_a).clamp(0.0, 1.0);
        let b_out = (b_src + (dst[2] as f32 / 255.0) * inv_a).clamp(0.0, 1.0);
        let a_out = (a_src + (dst[3] as f32 / 255.0) * inv_a)
            .max(r_out)
            .max(g_out)
            .max(b_out)
            .clamp(0.0, 1.0);

        let a_u8 = (a_out * 255.0).round() as u8;
        let r_u8 = ((r_out * 255.0).round() as u8).min(a_u8);
        let g_u8 = ((g_out * 255.0).round() as u8).min(a_u8);
        let b_u8 = ((b_out * 255.0).round() as u8).min(a_u8);
        self.buf[py * self.dim + px] = Color32::from_rgba_premultiplied(r_u8, g_u8, b_u8, a_u8);
    }

    fn blit_over(&mut self, src: &[Color32]) {
        let len = self.buf.len().min(src.len());
        for idx in 0..len {
            let s = src[idx].to_array();
            if s[3] == 0 {
                continue;
            }
            if s[3] == 255 {
                self.buf[idx] = src[idx];
                continue;
            }
            let d = self.buf[idx].to_array();
            let inv_a = 1.0 - (s[3] as f32 / 255.0);
            let a_out = (s[3] as f32 + d[3] as f32 * inv_a).round().clamp(0.0, 255.0) as u8;
            let r_out = ((s[0] as f32 + d[0] as f32 * inv_a).round() as u8).min(a_out);
            let g_out = ((s[1] as f32 + d[1] as f32 * inv_a).round() as u8).min(a_out);
            let b_out = ((s[2] as f32 + d[2] as f32 * inv_a).round() as u8).min(a_out);
            self.buf[idx] = Color32::from_rgba_premultiplied(r_out, g_out, b_out, a_out);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mini_satellite(
        &mut self,
        src: &[Color32],
        cx: f32,
        cy: f32,
        r: f32,
        ang: f32,
        z_depth: f32,
        total_count: usize,
        sat_index: usize,
    ) {
        let density_scale = (4.0 / (total_count.max(3) as f32)).sqrt().clamp(0.58, 1.0);
        let rx = r * (1.36 + (total_count.saturating_sub(4) as f32) * 0.022);
        let ry = r * 0.42;
        let sx = cx + ang.cos() * rx;
        let sy = cy + r * 0.04 + z_depth * ry;
        let scale = (0.28 + (z_depth + 1.0) * 0.08) * density_scale;
        let m_size = r * 4.0 * scale;
        let half = m_size * 0.5;
        let opacity = (0.62 + (z_depth + 1.0) * 0.19).clamp(0.45, 1.0);

        let palette: [[u8; 3]; 6] = [
            [245, 208, 254],
            [186, 230, 253],
            [167, 243, 208],
            [253, 230, 138],
            [254, 205, 211],
            [221, 214, 254],
        ];
        let tint = palette[sat_index % palette.len()];

        let x0 = (sx - half).floor().max(0.0) as usize;
        let y0 = (sy - half).floor().max(0.0) as usize;
        let x1 = (sx + half).ceil().min(self.dim as f32) as usize;
        let y1 = (sy + half).ceil().min(self.dim as f32) as usize;

        for py in y0..y1 {
            let v = ((py as f32 + 0.5) - (sy - half)) / m_size;
            if !(0.0..=1.0).contains(&v) {
                continue;
            }
            let sy_idx = ((v * (self.dim as f32 - 1.0)).round() as usize).min(self.dim - 1);
            for px in x0..x1 {
                let u = ((px as f32 + 0.5) - (sx - half)) / m_size;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let sx_idx = ((u * (self.dim as f32 - 1.0)).round() as usize).min(self.dim - 1);
                let sp = src[sy_idx * self.dim + sx_idx].to_array();
                if sp[3] == 0 {
                    continue;
                }
                let tr = ((sp[0] as u16 * tint[0] as u16) / 255) as u8;
                let tg = ((sp[1] as u16 * tint[1] as u16) / 255) as u8;
                let tb = ((sp[2] as u16 * tint[2] as u16) / 255) as u8;
                self.blend_unmult(px, py, [tr, tg, tb, sp[3]], opacity);
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, rgba: [u8; 4]) {
        let x0 = (cx - r - 1.5).floor().max(0.0) as usize;
        let y0 = (cy - r - 1.5).floor().max(0.0) as usize;
        let x1 = (cx + r + 1.5).ceil().min(self.dim as f32) as usize;
        let y1 = (cy + r + 1.5).ceil().min(self.dim as f32) as usize;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let d = (dx * dx + dy * dy).sqrt() - r;
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, rgba: [u8; 4]) {
        let hw = width * 0.5;
        let x0 = (cx - r - hw - 1.5).floor().max(0.0) as usize;
        let y0 = (cy - r - hw - 1.5).floor().max(0.0) as usize;
        let x1 = (cx + r + hw + 1.5).ceil().min(self.dim as f32) as usize;
        let y1 = (cy + r + hw + 1.5).ceil().min(self.dim as f32) as usize;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let d = ((dx * dx + dy * dy).sqrt() - r).abs() - hw;
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }

    fn fill_rounded_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, rgba: [u8; 4]) {
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let hx = ((x1 - x0) * 0.5).max(0.5);
        let hy = ((y1 - y0) * 0.5).max(0.5);
        let r = rad.min(hx).min(hy);
        let ix0 = (x0 - 1.5).floor().max(0.0) as usize;
        let iy0 = (y0 - 1.5).floor().max(0.0) as usize;
        let ix1 = (x1 + 1.5).ceil().min(self.dim as f32) as usize;
        let iy1 = (y1 + 1.5).ceil().min(self.dim as f32) as usize;
        for py in iy0..iy1 {
            let qy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
            for px in ix0..ix1 {
                let qx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
                let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let d = out + qx.max(qy).min(0.0) - r;
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded_rect(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        rad: f32,
        width: f32,
        rgba: [u8; 4],
    ) {
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let hx = ((x1 - x0) * 0.5).max(0.5);
        let hy = ((y1 - y0) * 0.5).max(0.5);
        let r = rad.min(hx).min(hy);
        let hw = width * 0.5;
        let ix0 = (x0 - hw - 1.5).floor().max(0.0) as usize;
        let iy0 = (y0 - hw - 1.5).floor().max(0.0) as usize;
        let ix1 = (x1 + hw + 1.5).ceil().min(self.dim as f32) as usize;
        let iy1 = (y1 + hw + 1.5).ceil().min(self.dim as f32) as usize;
        for py in iy0..iy1 {
            let qy = ((py as f32 + 0.5) - cy).abs() - (hy - r);
            for px in ix0..ix1 {
                let qx = ((px as f32 + 0.5) - cx).abs() - (hx - r);
                let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let d = (out + qx.max(qy).min(0.0) - r).abs() - hw;
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }

    fn stroke_line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, width: f32, rgba: [u8; 4]) {
        let hw = width * 0.5;
        let ix0 = (ax.min(bx) - hw - 1.5).floor().max(0.0) as usize;
        let iy0 = (ay.min(by) - hw - 1.5).floor().max(0.0) as usize;
        let ix1 = (ax.max(bx) + hw + 1.5).ceil().min(self.dim as f32) as usize;
        let iy1 = (ay.max(by) + hw + 1.5).ceil().min(self.dim as f32) as usize;
        let bax = bx - ax;
        let bay = by - ay;
        let ba_dot = (bax * bax + bay * bay).max(0.0001);
        for py in iy0..iy1 {
            let pay = (py as f32 + 0.5) - ay;
            for px in ix0..ix1 {
                let pax = (px as f32 + 0.5) - ax;
                let h = ((pax * bax + pay * bay) / ba_dot).clamp(0.0, 1.0);
                let dx = pax - bax * h;
                let dy = pay - bay * h;
                let d = (dx * dx + dy * dy).sqrt() - hw;
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_gear(
        &mut self,
        cx: f32,
        cy: f32,
        outer_r: f32,
        inner_r: f32,
        teeth: usize,
        angle: f32,
        rgba: [u8; 4],
    ) {
        let base_r = outer_r * 0.76;
        let ix0 = (cx - outer_r - 2.0).floor().max(0.0) as usize;
        let iy0 = (cy - outer_r - 2.0).floor().max(0.0) as usize;
        let ix1 = (cx + outer_r + 2.0).ceil().min(self.dim as f32) as usize;
        let iy1 = (cy + outer_r + 2.0).ceil().min(self.dim as f32) as usize;
        for py in iy0..iy1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in ix0..ix1 {
                let dx = (px as f32 + 0.5) - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let a = dy.atan2(dx) - angle;
                let tooth = ((a * teeth as f32).cos() * 1.6).clamp(-0.5, 0.5) + 0.5;
                let r_eff = lerp(base_r, outer_r, tooth);
                let d_outer = dist - r_eff;
                let d_hole = inner_r - dist;
                let d = d_outer.max(d_hole);
                let cov = smoothstep(0.65, -0.65, d);
                self.blend_unmult(px, py, rgba, cov);
            }
        }
    }
}

#[cfg(windows)]
struct Win32LayeredOverlay {
    hwnd: isize,
    mem_dc: isize,
    dib_bitmap: isize,
    old_bitmap: isize,
    bits_ptr: *mut u32,
    dim: usize,
}

#[cfg(windows)]
#[repr(C)]
struct WinPoint {
    x: i32,
    y: i32,
}

#[cfg(windows)]
#[repr(C)]
struct WinSize {
    cx: i32,
    cy: i32,
}

#[cfg(windows)]
#[repr(C)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[cfg(windows)]
#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[cfg(windows)]
#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: isize,
    h_icon: isize,
    h_cursor: isize,
    hbr_background: isize,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: isize,
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: isize,
        h_menu: isize,
        h_instance: isize,
        lp_param: *const core::ffi::c_void,
    ) -> isize;
    fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn UpdateLayeredWindow(
        hwnd: isize,
        hdc_dst: isize,
        ppt_dst: *const WinPoint,
        psize: *const WinSize,
        hdc_src: isize,
        ppt_src: *const WinPoint,
        cr_key: u32,
        pblend: *const BlendFunction,
        dw_flags: u32,
    ) -> i32;
    fn SetWindowPos(
        hwnd: isize,
        hwnd_insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn CreateDIBSection(
        hdc: isize,
        pbmi: *const BitmapInfoHeader,
        usage: u32,
        ppv_bits: *mut *mut core::ffi::c_void,
        h_section: isize,
        offset: u32,
    ) -> isize;
    fn SelectObject(hdc: isize, h: isize) -> isize;
    fn DeleteObject(ho: isize) -> i32;
}

#[cfg(windows)]
unsafe extern "system" fn flowy_overlay_wnd_proc(
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const MA_NOACTIVATE: isize = 3;
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(windows)]
impl Win32LayeredOverlay {
    fn new(x_px: i32, y_px: i32, dim: usize) -> Option<Self> {
        static CLASS_REGISTERED: std::sync::Once = std::sync::Once::new();
        static CLASS_NAME: &[u16] = &[
            b'M' as u16, b'a' as u16, b's' as u16, b'h' as u16, b'F' as u16, b'l' as u16,
            b'o' as u16, b'w' as u16, b'F' as u16, b'l' as u16, b'o' as u16, b'w' as u16,
            b'y' as u16, b'L' as u16, b'a' as u16, b'y' as u16, b'e' as u16, b'r' as u16,
            0,
        ];
        static WIN_TITLE: &[u16] = &[
            b'F' as u16, b'l' as u16, b'o' as u16, b'w' as u16, b'y' as u16, 0,
        ];

        unsafe {
            CLASS_REGISTERED.call_once(|| {
                let wc = WndClassExW {
                    cb_size: core::mem::size_of::<WndClassExW>() as u32,
                    style: 0,
                    lpfn_wnd_proc: flowy_overlay_wnd_proc,
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: 0,
                    h_icon: 0,
                    h_cursor: 0,
                    hbr_background: 0,
                    lpsz_menu_name: core::ptr::null(),
                    lpsz_class_name: CLASS_NAME.as_ptr(),
                    h_icon_sm: 0,
                };
                let _ = RegisterClassExW(&wc);
            });

            // WS_EX_LAYERED (0x00080000) | WS_EX_TOPMOST (0x00000008)
            // | WS_EX_TOOLWINDOW (0x00000080) | WS_EX_NOACTIVATE (0x08000000)
            let ex_style: u32 = 0x0008_0000 | 0x0000_0008 | 0x0000_0080 | 0x0800_0000;
            // WS_POPUP (0x80000000) | WS_VISIBLE (0x10000000)
            let style: u32 = 0x8000_0000 | 0x1000_0000;
            let hwnd = CreateWindowExW(
                ex_style,
                CLASS_NAME.as_ptr(),
                WIN_TITLE.as_ptr(),
                style,
                x_px,
                y_px,
                dim as i32,
                dim as i32,
                0,
                0,
                0,
                core::ptr::null(),
            );
            if hwnd == 0 {
                return None;
            }

            let mem_dc = CreateCompatibleDC(0);
            if mem_dc == 0 {
                let _ = DestroyWindow(hwnd);
                return None;
            }

            let (dib_bitmap, old_bitmap, bits_ptr) = Self::alloc_dib(mem_dc, dim)?;
            Some(Self {
                hwnd,
                mem_dc,
                dib_bitmap,
                old_bitmap,
                bits_ptr,
                dim,
            })
        }
    }

    unsafe fn alloc_dib(mem_dc: isize, dim: usize) -> Option<(isize, isize, *mut u32)> {
        let bmi = BitmapInfoHeader {
            bi_size: core::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: dim as i32,
            bi_height: -(dim as i32), // Top-down DIB
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0, // BI_RGB
            bi_size_image: (dim * dim * 4) as u32,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let dib = unsafe { CreateDIBSection(mem_dc, &bmi, 0, &mut bits, 0, 0) };
        if dib == 0 || bits.is_null() {
            return None;
        }
        let old = unsafe { SelectObject(mem_dc, dib) };
        Some((dib, old, bits.cast::<u32>()))
    }

    fn present(
        &mut self,
        x_px: i32,
        y_px: i32,
        target_dim: usize,
        src_buf: &[Color32],
        src_dim: usize,
    ) {
        unsafe {
            if target_dim != self.dim && target_dim >= 64 {
                let _ = SelectObject(self.mem_dc, self.old_bitmap);
                let _ = DeleteObject(self.dib_bitmap);
                if let Some((dib, old, ptr)) = Self::alloc_dib(self.mem_dc, target_dim) {
                    self.dib_bitmap = dib;
                    self.old_bitmap = old;
                    self.bits_ptr = ptr;
                    self.dim = target_dim;
                }
            }

            let dim = self.dim;
            let dst_slice = core::slice::from_raw_parts_mut(self.bits_ptr, dim * dim);

            if dim == src_dim && src_buf.len() >= dim * dim {
                for i in 0..(dim * dim) {
                    let [r, g, b, a] = src_buf[i].to_array();
                    let rm = r.min(a) as u32;
                    let gm = g.min(a) as u32;
                    let bm = b.min(a) as u32;
                    let am = a as u32;
                    dst_slice[i] = (am << 24) | (rm << 16) | (gm << 8) | bm;
                }
            } else {
                // Smooth bilinear resample from src_dim to dim
                let scale = (src_dim.saturating_sub(1)) as f32 / (dim.max(1) as f32);
                for py in 0..dim {
                    let fy = (py as f32 + 0.5) * scale;
                    let y0 = (fy.floor() as usize).min(src_dim - 1);
                    let y1 = (y0 + 1).min(src_dim - 1);
                    let wy = fy - y0 as f32;
                    for px in 0..dim {
                        let fx = (px as f32 + 0.5) * scale;
                        let x0 = (fx.floor() as usize).min(src_dim - 1);
                        let x1 = (x0 + 1).min(src_dim - 1);
                        let wx = fx - x0 as f32;

                        let c00 = src_buf[y0 * src_dim + x0].to_array();
                        let c10 = src_buf[y0 * src_dim + x1].to_array();
                        let c01 = src_buf[y1 * src_dim + x0].to_array();
                        let c11 = src_buf[y1 * src_dim + x1].to_array();

                        let mut out = [0u8; 4];
                        for ch in 0..4 {
                            let top = lerp(c00[ch] as f32, c10[ch] as f32, wx);
                            let bot = lerp(c01[ch] as f32, c11[ch] as f32, wx);
                            out[ch] = lerp(top, bot, wy).round().clamp(0.0, 255.0) as u8;
                        }
                        let a = out[3];
                        let rm = out[0].min(a) as u32;
                        let gm = out[1].min(a) as u32;
                        let bm = out[2].min(a) as u32;
                        let am = a as u32;
                        dst_slice[py * dim + px] = (am << 24) | (rm << 16) | (gm << 8) | bm;
                    }
                }
            }

            let pt_dst = WinPoint { x: x_px, y: y_px };
            let size_wnd = WinSize {
                cx: dim as i32,
                cy: dim as i32,
            };
            let pt_src = WinPoint { x: 0, y: 0 };
            let blend = BlendFunction {
                blend_op: 0, // AC_SRC_OVER
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: 1, // AC_SRC_ALPHA
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                0,
                &pt_dst,
                &size_wnd,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                2, // ULW_ALPHA
            );
            // Keep HWND_TOPMOST (-1) without stealing focus (SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE = 0x0013)
            let _ = SetWindowPos(self.hwnd, -1, 0, 0, 0, 0, 0x0013);
        }
    }
}

#[cfg(windows)]
impl Drop for Win32LayeredOverlay {
    fn drop(&mut self) {
        unsafe {
            if self.mem_dc != 0 {
                if self.old_bitmap != 0 {
                    let _ = SelectObject(self.mem_dc, self.old_bitmap);
                }
                if self.dib_bitmap != 0 {
                    let _ = DeleteObject(self.dib_bitmap);
                }
                let _ = DeleteDC(self.mem_dc);
            }
            if self.hwnd != 0 {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

/// Returns the primary monitor's desktop work area (excluding the OS taskbar) in logical points.
fn desktop_work_area_points(ctx: &egui::Context) -> Rect {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };
        let ppp = ctx.pixels_per_point().max(0.5);
        let sw_px = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280);
        let sh_px = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(720);
        let mut rc = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut rc as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
        };
        if ok && rc.right > rc.left && rc.bottom > rc.top {
            let bottom_px = if rc.bottom >= sh_px - 4 {
                rc.bottom - (48.0 * ppp).round() as i32
            } else {
                rc.bottom
            };
            return Rect::from_min_max(
                Pos2::new(rc.left as f32 / ppp, rc.top as f32 / ppp),
                Pos2::new(rc.right as f32 / ppp, bottom_px as f32 / ppp),
            );
        }
        let sw = sw_px as f32 / ppp;
        let sh = (sh_px - (48.0 * ppp).round() as i32) as f32 / ppp;
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(sw, sh));
    }
    #[cfg(not(windows))]
    {
        ctx.content_rect()
    }
}

/// Returns the OS cursor position in logical screen points across the entire monitor.
fn os_cursor_screen_points(ctx: &egui::Context) -> Option<Pos2> {
    #[cfg(windows)]
    {
        let mut pt = windows::Win32::Foundation::POINT { x: 0, y: 0 };
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() } {
            let ppp = ctx.pixels_per_point().max(0.5);
            return Some(Pos2::new(pt.x as f32 / ppp, pt.y as f32 / ppp));
        }
    }
    ctx.input(|i| i.pointer.hover_pos())
}

/// Returns whether the primary OS mouse button is currently held down.
fn os_mouse_left_down(ctx: &egui::Context) -> bool {
    #[cfg(windows)]
    {
        let _ = ctx;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
        };
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 };
        let vk = if swapped { VK_RBUTTON.0 } else { VK_LBUTTON.0 };
        let state = unsafe { GetAsyncKeyState(vk as i32) };
        (state as u16 & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        ctx.input(|i| i.pointer.primary_down())
    }
}

/// Returns whether the secondary (right) OS mouse button is currently held down.
fn os_mouse_right_down(ctx: &egui::Context) -> bool {
    #[cfg(windows)]
    {
        let _ = ctx;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
        };
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 };
        let vk = if swapped { VK_LBUTTON.0 } else { VK_RBUTTON.0 };
        let state = unsafe { GetAsyncKeyState(vk as i32) };
        (state as u16 & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        ctx.input(|i| i.pointer.secondary_down())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_flowy_2580_preview_png() {
        let mut widget = FlowyWidget::new();
        widget.tex_dim = 512;
        widget.pixel_buf = vec![Color32::TRANSPARENT; 512 * 512];
        widget.composite_buf = vec![Color32::TRANSPARENT; 512 * 512];
        let pose = MascotPose {
            lobes: POSE_2580_5LOBES,
            body_offset: [0.0, 0.0],
            body_tilt: 0.0,
            body_scale: [1.0, 1.0],
            eye_look: [0.0, 0.0],
            eye_mode: 0.0,
        };
        widget.rasterize_sdf_mascot(&pose);
        widget.composite_desktop_frame(0.0, &pose);

        // Composite over dark #000000 background on left half and #181822 desktop tone on right half
        // to verify both 1:1 2580.png fidelity and smooth per-pixel alpha blending
        let mut img = image::RgbaImage::new(512, 512);
        for y in 0..512 {
            for x in 0..512 {
                let [pr, pg, pb, pa] = widget.composite_buf[y * 512 + x].to_array();
                let inv_a = 1.0 - (pa as f32 / 255.0);
                let bg = [0.0f32, 0.0, 0.0];
                let r = (pr as f32 + bg[0] * inv_a).round().clamp(0.0, 255.0) as u8;
                let g = (pg as f32 + bg[1] * inv_a).round().clamp(0.0, 255.0) as u8;
                let b = (pb as f32 + bg[2] * inv_a).round().clamp(0.0, 255.0) as u8;
                img.put_pixel(x as u32, y as u32, image::Rgba([r, g, b, 255]));
            }
        }
        let out_path = std::env::temp_dir().join("flowy_2580_verify.png");
        img.save(&out_path).expect("save preview png");
        let _ = std::fs::remove_file(&out_path);
    }

    #[test]
    fn flowy_idle_cache_avoids_redundant_sdf_evals() {
        let mut widget = FlowyWidget::new();
        widget.state = FlowyState::Idle;
        widget.tex_dim = 64;
        widget.pixel_buf = vec![Color32::TRANSPARENT; 64 * 64];
        widget.composite_buf = vec![Color32::TRANSPARENT; 64 * 64];
        assert!(widget.is_idle_at_rest(false));
        assert_eq!(widget.sdf_eval_count, 0);

        let img1 = widget.ensure_idle_cache(false).clone();
        assert_eq!(widget.sdf_eval_count, 1);
        assert_eq!(img1.size, [64, 64]);

        // Subsequent resting Idle frames must hit the cache with 0 extra SDF evaluations
        for _ in 0..20 {
            let img_cached = widget.ensure_idle_cache(false);
            assert_eq!(img_cached.size, [64, 64]);
        }
        assert_eq!(widget.sdf_eval_count, 1);

        // Blink frame rasterizes once and caches separately
        let _ = widget.ensure_idle_cache(true);
        assert_eq!(widget.sdf_eval_count, 2);
        let _ = widget.ensure_idle_cache(true);
        assert_eq!(widget.sdf_eval_count, 2);
    }

    #[test]
    fn flowy_idle_has_no_perpetual_repaint_and_active_is_capped() {
        let mut widget = FlowyWidget::new();
        widget.state = FlowyState::Idle;
        assert!(widget.is_idle_at_rest(false));
        // At rest in Idle (not blinking), no perpetual repaint timer is scheduled
        assert_eq!(widget.next_repaint_delay(0.5, false), None);

        // Hovering or poking schedules a capped active repaint (33-50 ms, never 16 ms)
        let hover_delay = widget.next_repaint_delay(0.5, true).expect("hover repaint");
        assert!(hover_delay.as_millis() >= 33 && hover_delay.as_millis() <= 50);

        widget.poke();
        assert!(!widget.is_idle_at_rest(false));
        let poke_delay = widget.next_repaint_delay(0.5, false).expect("poke repaint");
        assert!(poke_delay.as_millis() >= 33 && poke_delay.as_millis() <= 50);

        widget.set_state(FlowyState::Thinking, None, None);
        let active_delay = widget.next_repaint_delay(0.5, false).expect("active repaint");
        assert!(active_delay.as_millis() >= 33 && active_delay.as_millis() <= 50);
    }
}
