use super::*;

impl DesktopApp {
    /// True when an "Enhance" request is in flight for the given composer.
    pub(super) fn is_enhancing(&self, target_home: bool) -> bool {
        match (&self.enhancing_target, target_home) {
            (Some(EnhanceTarget::Home), true) => true,
            (Some(EnhanceTarget::Conversation(id)), false) => {
                matches!(&self.screen, Screen::Conversation(cur) if cur == id)
            }
            _ => false,
        }
    }

    pub(super) fn trigger_enhance_prompt(&mut self, target_home: bool) {
        if self.enhancing_target.is_some() {
            return;
        }
        let raw = if target_home {
            self.composer.trim().to_string()
        } else {
            self.chat_input.trim().to_string()
        };
        if raw.is_empty() {
            self.toast(
                self.tr(
                    "Type a prompt first before enhancing.",
                    "Écrivez d'abord un prompt avant de l'améliorer.",
                ),
                true,
            );
            return;
        }
        let ws_path = if target_home {
            self.selected_workspace
                .as_ref()
                .map(|w| std::path::PathBuf::from(&w.path))
        } else {
            self.current_conversation()
                .and_then(|c| c.normalized_workspace())
                .map(std::path::PathBuf::from)
        };
        let target = if target_home {
            EnhanceTarget::Home
        } else {
            match &self.screen {
                Screen::Conversation(id) => EnhanceTarget::Conversation(id.clone()),
                _ => return,
            }
        };
        self.enhancing_target = Some(target.clone());
        let (prov_id, model_id) = self.active_conversation_provider_and_model();
        let llm = self
            .llm
            .with_conversation_model(Some(&format!("{prov_id}:{model_id}")));
        let prefs = self.prefs.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = crate::engine::enhance_user_prompt(&llm, &prefs, &raw, ws_path.as_deref());
            deliver(&tx, &ctx, Msg::PromptEnhanced(target, res));
        });
    }

    pub(super) fn submit(&mut self) {
        self.sync_composer_images_from_text();
        let raw_text = self.composer.trim().to_string();
        if (raw_text.is_empty() && self.current_images().is_empty()) || self.is_creating {
            return;
        }
        if self.current_images().is_empty() && self.try_execute_slash_command(&raw_text, true) {
            return;
        }
        let payload = self.take_composed_payload(&raw_text);
        self.composer.clear();
        self.set_draft(HOME_DRAFT_KEY, String::new());
        let working_dir = self.selected_workspace.as_ref().map(|w| w.path.clone());
        self.create_conversation(Some(payload), working_dir);
    }

    /// Returns `(cmd_to_insert, badge, description, fill_only)` for matching `/` slash commands.
    pub(super) fn matching_slash_items(&self, raw_input: &str) -> Vec<(String, String, String, bool)> {
        let trimmed = raw_input.trim_start();
        if !trimmed.starts_with('/') || trimmed.contains('\n') {
            return Vec::new();
        }
        let lower = trimmed.to_ascii_lowercase();

        // Special case: when typing `/model` or `/model <filter>`, list models to switch to!
        if lower == "/model" || lower.starts_with("/model ") {
            let filter = lower.strip_prefix("/model").unwrap_or("").trim();
            let active_provider = self.llm.active.clone();
            let active_model = self.llm.model();
            let mut items = Vec::new();
            for p in providers::PROVIDERS {
                let has_key = self
                    .llm
                    .providers
                    .get(p.id)
                    .is_some_and(|e| !e.api_key.trim().is_empty())
                    || providers::is_local_provider(p.id);
                for m in self.llm.available_models(p.id) {
                    let full_spec = format!("{}:{}", p.id, m);
                    if !filter.is_empty()
                        && !m.to_ascii_lowercase().contains(filter)
                        && !p.id.to_ascii_lowercase().contains(filter)
                        && !p.label.to_ascii_lowercase().contains(filter)
                    {
                        continue;
                    }
                    let is_current = p.id == active_provider && m == active_model;
                    let badge = if is_current {
                        self.tr("Active ✓", "Actif ✓")
                    } else if has_key {
                        format!("{} · Prêt", p.label)
                    } else {
                        p.label.to_string()
                    };
                    let cmd_str = if p.id == active_provider {
                        format!("/model {m}")
                    } else {
                        format!("/model {full_spec}")
                    };
                    let desc = format!("Basculer sur {} ({})", m, p.label);
                    items.push((cmd_str, badge, desc, false));
                }
            }
            if items.is_empty() && !filter.is_empty() {
                items.push((
                    format!("/model {filter}"),
                    self.llm.info().label.to_string(),
                    format!("Définir le modèle personnalisé '{filter}'"),
                    false,
                ));
            }
            return items;
        }

        // Special case: when typing `/mode` or `/mode <filter>`, list agent modes with dedicated system prompts!
        if lower == "/mode" || lower.starts_with("/mode ") {
            let filter = lower.strip_prefix("/mode").unwrap_or("").trim();
            let active_mode = self.prefs.agent_mode.trim().to_ascii_lowercase();
            let mut items = Vec::new();
            for &(id, badge, desc) in crate::engine::AGENT_MODES {
                if !filter.is_empty()
                    && !id.to_ascii_lowercase().contains(filter)
                    && !badge.to_ascii_lowercase().contains(filter)
                    && !desc.to_ascii_lowercase().contains(filter)
                {
                    continue;
                }
                let is_current = id == active_mode || (active_mode.is_empty() && id == "code");
                let b = if is_current {
                    format!("{badge} · Actif ✓")
                } else {
                    badge.to_string()
                };
                items.push((
                    format!("/mode {id}"),
                    b,
                    format!("{desc} (System Prompt dédié)"),
                    false,
                ));
            }
            return items;
        }

        if lower == "/effort"
            || lower == "/thinking"
            || lower.starts_with("/effort ")
            || lower.starts_with("/thinking ")
        {
            let filter = raw_input
                .trim_start()
                .find(char::is_whitespace)
                .map(|i| raw_input.trim_start()[i..].trim())
                .unwrap_or("");
            let active_effort =
                crate::llm::normalize_reasoning_effort(&self.prefs.reasoning_effort);
            let mut items = Vec::new();
            for &(id, _short, badge, desc) in crate::engine::REASONING_EFFORTS {
                if !filter.is_empty()
                    && !id.to_ascii_lowercase().contains(filter)
                    && !badge.to_ascii_lowercase().contains(filter)
                    && !desc.to_ascii_lowercase().contains(filter)
                {
                    continue;
                }
                let is_current = id == active_effort;
                let b = if is_current {
                    format!("{badge} · Actif ✓")
                } else {
                    badge.to_string()
                };
                items.push((
                    format!("/effort {id}"),
                    b,
                    desc.to_string(),
                    false,
                ));
            }
            return items;
        }

        // Special case: `/github` -> `/github pull` (user's repos with Org vs Normal distinction)
        // and `/github clone` (asks whether to enter a URL or pick one of the user's own repos).
        if lower == "/github"
            || lower == "/gh"
            || lower == "/pull"
            || lower == "/clone"
            || lower.starts_with("/github ")
            || lower.starts_with("/gh ")
            || lower.starts_with("/pull ")
            || lower.starts_with("/clone ")
        {
            let trimmed_start = raw_input.trim_start();
            let raw_after = trimmed_start
                .find(char::is_whitespace)
                .map(|i| trimmed_start[i..].trim())
                .unwrap_or("");
            let effective_after = if lower == "/pull" || lower.starts_with("/pull ") {
                if raw_after.is_empty() {
                    "pull".to_string()
                } else {
                    format!("pull {raw_after}")
                }
            } else if lower == "/clone" || lower.starts_with("/clone ") {
                if raw_after.is_empty() {
                    "clone".to_string()
                } else {
                    format!("clone {raw_after}")
                }
            } else {
                raw_after.to_string()
            };
            let after_lower = effective_after.to_ascii_lowercase();

            let active_ws_norm = self
                .current_conversation()
                .and_then(|c| c.normalized_workspace())
                .or_else(|| {
                    self.selected_workspace
                        .as_ref()
                        .map(|w| crate::model::normalize_workspace_path(&w.path))
                })
                .map(|p| p.to_lowercase());
            let local_projects = self.ordered_local_projects();
            let login = self.github.login.trim().to_string();

            let mut seen_repos = std::collections::HashSet::new();
            let mut all_remotes: Vec<crate::github::RemoteRepo> = Vec::new();
            for r in &self.github_remotes {
                if seen_repos.insert(r.full_name.to_lowercase()) {
                    let mut clone_r = r.clone();
                    if clone_r.owner.eq_ignore_ascii_case("MyMasha")
                        || (!login.is_empty() && !clone_r.owner.eq_ignore_ascii_case(&login))
                    {
                        clone_r.is_org = true;
                    }
                    all_remotes.push(clone_r);
                }
            }
            for cfg in &self.github.repos {
                if seen_repos.insert(cfg.full_name.to_lowercase()) {
                    let owner = cfg
                        .full_name
                        .split('/')
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    let is_org = owner.eq_ignore_ascii_case("MyMasha")
                        || (!login.is_empty() && !owner.eq_ignore_ascii_case(&login));
                    all_remotes.push(crate::github::RemoteRepo {
                        full_name: cfg.full_name.clone(),
                        owner,
                        default_branch: cfg.default_branch.clone(),
                        private: false,
                        is_org,
                        can_push: true,
                        description: String::new(),
                        updated_at: String::new(),
                    });
                }
            }
            // Sort so Organisation repos and Normal repos are cleanly grouped
            all_remotes.sort_by(|a, b| {
                b.is_org
                    .cmp(&a.is_org)
                    .then_with(|| b.updated_at.cmp(&a.updated_at))
                    .then_with(|| a.full_name.to_lowercase().cmp(&b.full_name.to_lowercase()))
            });

            let build_repo_row =
                |repo: &crate::github::RemoteRepo, cmd_prefix: &str, is_pull_mode: bool| {
                    let short_name = repo
                        .full_name
                        .split('/')
                        .nth(1)
                        .unwrap_or(&repo.full_name);
                    let local_match: Option<String> = self
                        .github
                        .repos
                        .iter()
                        .find(|c| c.full_name.eq_ignore_ascii_case(&repo.full_name))
                        .map(|c| c.local_path.clone())
                        .filter(|p| std::path::Path::new(p).is_dir())
                        .or_else(|| {
                            local_projects
                                .iter()
                                .find(|w| {
                                    w.name.eq_ignore_ascii_case(short_name)
                                        && std::path::Path::new(&w.path).is_dir()
                                })
                                .map(|w| w.path.clone())
                        });
                    let is_active = match (&local_match, &active_ws_norm) {
                        (Some(lp), Some(aw)) => {
                            crate::model::normalize_workspace_path(lp).eq_ignore_ascii_case(aw)
                        }
                        _ => false,
                    };
                    let is_cloned = local_match.is_some();
                    let vis = if repo.private { "Privé" } else { "Public" };
                    let kind_tag = if repo.is_org {
                        "🏢 ORG"
                    } else {
                        "👤 NORMAL"
                    };
                    let badge = if is_pull_mode {
                        if is_active {
                            format!("{kind_tag} · Actif · Pull ↻")
                        } else if is_cloned {
                            format!("{kind_tag} · Local · Pull ↻")
                        } else {
                            format!("{kind_tag} · Pull ⬇")
                        }
                    } else if is_cloned {
                        format!("{kind_tag} · Déjà local ↻")
                    } else {
                        format!("{kind_tag} · Cloner ⬇")
                    };
                    let desc = if repo.is_org {
                        if is_pull_mode {
                            format!(
                                "🏢 [ORG: {}] Pull & mettre à jour en local ({vis} · {})",
                                repo.owner, repo.default_branch
                            )
                        } else {
                            format!(
                                "🏢 [ORG: {}] Cloner en local ({vis} · {}) & lier à la conv",
                                repo.owner, repo.default_branch
                            )
                        }
                    } else if is_pull_mode {
                        format!(
                            "👤 [NORMAL: {}] Pull & mettre à jour en local ({vis} · {})",
                            repo.owner, repo.default_branch
                        )
                    } else {
                        format!(
                            "👤 [NORMAL: {}] Cloner en local ({vis} · {}) & lier à la conv",
                            repo.owner, repo.default_branch
                        )
                    };
                    (
                        format!("{cmd_prefix} {}", repo.full_name),
                        badge,
                        desc,
                        false,
                    )
                };

            let mut items = Vec::new();

            // ── MODE 1: `/github pull` -> ONLY our repo list with ORG vs NORMAL difference ──
            if after_lower == "pull" || after_lower.starts_with("pull ") {
                let pull_filter = effective_after
                    .get(4..)
                    .map(str::trim)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                for repo in &all_remotes {
                    let kind_kw = if repo.is_org { "org organisation" } else { "normal perso compte" };
                    if !pull_filter.is_empty()
                        && !repo.full_name.to_ascii_lowercase().contains(&pull_filter)
                        && !repo.description.to_ascii_lowercase().contains(&pull_filter)
                        && !kind_kw.contains(&pull_filter)
                    {
                        continue;
                    }
                    items.push(build_repo_row(repo, "/github pull", true));
                }
                if items.is_empty() {
                    if self.github_busy {
                        items.push((
                            "/github pull".to_string(),
                            "Sync… ↻".to_string(),
                            "Chargement de vos dépôts GitHub (Organisation & Normal)…"
                                .to_string(),
                            true,
                        ));
                    } else if !pull_filter.is_empty() {
                        items.push((
                            format!("/github pull {pull_filter}"),
                            "Pull ↻".to_string(),
                            format!("Pull et mettre à jour '{pull_filter}' en local"),
                            false,
                        ));
                    }
                }
                return items;
            }

            // ── MODE 2: `/github clone` -> Asks whether to put a URL or pick one of our repos ──
            if after_lower == "clone" || after_lower.starts_with("clone ") {
                let clone_rest = effective_after.get(5..).map(str::trim).unwrap_or("");
                let clone_lower = clone_rest.to_ascii_lowercase();

                if clone_rest.is_empty() {
                    items.push((
                        "/github clone url".to_string(),
                        "🌐 Mettre une URL".to_string(),
                        "Cloner en entrant une URL GitHub externe (ex: https://github.com/owner/repo)"
                            .to_string(),
                        true,
                    ));
                    items.push((
                        "/github clone mes-repos".to_string(),
                        "📁 Un des nôtres (Org / Normal)".to_string(),
                        "Choisir parmi notre liste de dépôts GitHub (Organisation & Compte normal)"
                            .to_string(),
                        true,
                    ));
                    return items;
                }

                if clone_lower == "url"
                    || clone_lower.starts_with("url ")
                    || clone_lower.starts_with("http://")
                    || clone_lower.starts_with("https://")
                    || clone_lower.starts_with("github.com/")
                    || clone_lower.starts_with("git@")
                {
                    let url_val = if clone_lower == "url" {
                        ""
                    } else if clone_lower.starts_with("url ") {
                        clone_rest[3..].trim()
                    } else {
                        clone_rest
                    };
                    if url_val.is_empty() || url_val.eq_ignore_ascii_case("https://github.com/") {
                        items.push((
                            "/github clone url https://github.com/".to_string(),
                            "🌐 URL GitHub".to_string(),
                            "Tapez ou collez l'URL GitHub après 'https://github.com/' puis appuyez sur Entrée"
                                .to_string(),
                            true,
                        ));
                    } else {
                        items.push((
                            format!("/github clone {url_val}"),
                            "🌐 Cloner l'URL ⬇".to_string(),
                            format!(
                                "Cloner le dépôt depuis l'URL '{url_val}' en local & lier à la conversation"
                            ),
                            false,
                        ));
                    }
                    return items;
                }

                let repo_filter = if clone_lower == "mes-repos" || clone_lower == "nos-repos" {
                    String::new()
                } else if let Some(r) = clone_lower
                    .strip_prefix("mes-repos ")
                    .or_else(|| clone_lower.strip_prefix("nos-repos "))
                {
                    r.trim().to_string()
                } else {
                    clone_lower.clone()
                };

                for repo in &all_remotes {
                    let kind_kw = if repo.is_org { "org organisation" } else { "normal perso compte" };
                    if !repo_filter.is_empty()
                        && !repo.full_name.to_ascii_lowercase().contains(&repo_filter)
                        && !repo.description.to_ascii_lowercase().contains(&repo_filter)
                        && !kind_kw.contains(&repo_filter)
                    {
                        continue;
                    }
                    items.push(build_repo_row(repo, "/github clone", false));
                }

                if !repo_filter.is_empty()
                    && !items.iter().any(|(c, _, _, _)| {
                        c.eq_ignore_ascii_case(&format!("/github clone {clone_rest}"))
                    })
                {
                    items.push((
                        format!("/github clone {clone_rest}"),
                        "🌐 Cloner URL / Dépôt ⬇".to_string(),
                        format!("Cloner '{clone_rest}' en local & lier à la conversation"),
                        false,
                    ));
                }
                return items;
            }

            // ── MODE 0: Root `/github` -> Choose between `pull` and `clone` ──
            if after_lower.is_empty() || "pull".starts_with(&after_lower) {
                items.push((
                    "/github pull".to_string(),
                    "🏢 ORG & 👤 NORMAL ↻".to_string(),
                    "Pull un de vos dépôts en local (liste de vos dépôts Organisation & Compte normal)"
                        .to_string(),
                    true,
                ));
            }
            if after_lower.is_empty() || "clone".starts_with(&after_lower) {
                items.push((
                    "/github clone".to_string(),
                    "🌐 URL ou Vos dépôts ⬇".to_string(),
                    "Cloner un dépôt (demande si vous mettez une URL ou un de vos dépôts)"
                        .to_string(),
                    true,
                ));
            }
            if after_lower.is_empty()
                || "refresh".starts_with(&after_lower)
                || "actualiser".starts_with(&after_lower)
            {
                items.push((
                    "/github refresh".to_string(),
                    if self.github_busy {
                        "Sync… ↻".to_string()
                    } else {
                        "Actualiser ↻".to_string()
                    },
                    "Rafraîchir la liste de vos dépôts depuis GitHub (Organisation & Normal)"
                        .to_string(),
                    false,
                ));
            }
            // If user typed `/github <some_repo>` directly, also show matching repos
            if !after_lower.is_empty() {
                for repo in &all_remotes {
                    if repo.full_name.to_ascii_lowercase().contains(&after_lower) {
                        items.push(build_repo_row(repo, "/github pull", true));
                    }
                }
            }
            return items;
        }

        let current_model = self.llm.model();
        let active_effort = crate::llm::normalize_reasoning_effort(&self.prefs.reasoning_effort);
        let active_mode_badge = crate::engine::AGENT_MODES
            .iter()
            .find(|(id, _, _)| *id == self.prefs.agent_mode.as_str())
            .map(|(_, b, _)| *b)
            .unwrap_or("💻 Code");
        let catalog: Vec<(&str, &str, &str, bool)> = vec![
            (
                "/github",
                "pull / clone",
                "GitHub : /github pull (vos dépôts Org & Normal) ou /github clone (URL ou vos dépôts)",
                true,
            ),
            (
                "/effort",
                active_effort,
                "Régler l'effort de réflexion ou activer le Routeur Auto ('auto' : Speed -> Réflexion Max)",
                true,
            ),
            (
                "/enhance",
                "✦ Améliorer",
                "Améliorer, structurer et enrichir votre prompt avec le contexte du projet (/enhance [prompt])",
                false,
            ),
            (
                "/direct",
                "◉ Mode en Direct",
                "Ouvrir le Mode en Direct avec l'IA (Voix: Phonon 40M · Texte: Kyutai STT 1B · Raisonnement: LFM3 1.7B / DeepSeek)",
                false,
            ),
            (
                "/voice",
                "🎤 Dictée vocale",
                "Parler au microphone pour transformer votre voix en phrase en direct (/voice)",
                false,
            ),
            (
                "/mode",
                active_mode_badge,
                "Changer le mode de l'agent et son System Prompt dédié (code, architect, debug, autonomous, fast)",
                true,
            ),
            (
                "/btw",
                "Question rapide",
                "Poser une question rapide en parallèle sans interrompre ni polluer la tâche en cours (/btw <question>)",
                true,
            ),
            (
                "/model",
                &current_model,
                "Changer instantanément de modèle IA ou de fournisseur (/model <nom>)",
                true,
            ),
            (
                "/queue",
                "File d'attente",
                "Ajouter un message dans la file d'attente pendant que l'agent travaille (/queue <message>)",
                true,
            ),
            (
                "/init",
                "MASHFLOW.md",
                "Initialiser la mémoire persistante du projet (MASHFLOW.md) à la racine du workspace",
                false,
            ),
            (
                "/learn",
                "Mémoire +",
                "Mémoriser une règle ou préférence permanente dans MASHFLOW.md (/learn <règle>)",
                true,
            ),
            (
                "/browser",
                "Codex Browser",
                "Ouvrir le navigateur intégré avec souris virtuelle ou visiter une URL (/browser [url])",
                false,
            ),
            (
                "/compact",
                "Condenseur 90%",
                "Compresser le contexte de la conversation via l'IA sans limite de sortie",
                false,
            ),
            (
                "/goal",
                "Autonome",
                "Lancer un objectif autonome approfondi avec auto-vérification (/goal <objectif>)",
                true,
            ),
            (
                "/review",
                "Git Diff",
                "Ouvrir les modifications Git ou demander une revue complète du code (/review)",
                false,
            ),
            (
                "/cost",
                "Tokens & Prix",
                "Afficher le détail des tokens (entrée/sortie, tk/s) et le coût en $ de la session",
                false,
            ),
            (
                "/clear",
                "Nouveau chat",
                "Démarrer une nouvelle conversation propre dans le projet actuel",
                false,
            ),
            (
                "/forge",
                "Créer Skill/MCP/Plugin",
                "Demander à l'IA de créer et activer dynamiquement un Skill, MCP ou Plugin (/forge <description>)",
                true,
            ),
            (
                "/create-skill",
                "Skill dynamique",
                "Créer et charger à chaud un nouveau Skill IA sans relancer l'application",
                true,
            ),
            (
                "/create-mcp",
                "Serveur MCP dynamique",
                "Créer et connecter à chaud un serveur MCP (stdio ou HTTP/SSE) sans relancer l'app",
                true,
            ),
            (
                "/create-plugin",
                "Plugin complet dynamique",
                "Créer et activer à chaud un Plugin complet (Skill + MCP + script) sans relancer l'app",
                true,
            ),
            (
                "/skills",
                "Claude/Codex/Gemini",
                "Ouvrir les skills ou importer un skill depuis un lien GitHub (/skills [url])",
                false,
            ),
            (
                "/stop",
                "Arrêt forcé",
                "Arrêter immédiatement l'agent en cours d'exécution",
                false,
            ),
            (
                "/help",
                "Aide /",
                "Afficher la liste complète des commandes slash disponibles",
                false,
            ),
        ];

        // If user already typed `/cmd something`, don't block normal Enter submission with the generic menu
        if trimmed.contains(' ') {
            return Vec::new();
        }

        catalog
            .into_iter()
            .filter(|(cmd, _, _, _)| cmd.starts_with(&lower) || lower == "/")
            .map(|(cmd, badge, desc, fill_only)| {
                (
                    cmd.to_string(),
                    badge.to_string(),
                    desc.to_string(),
                    fill_only,
                )
            })
            .collect()
    }

    pub(super) fn try_execute_slash_command(&mut self, raw_input: &str, is_home: bool) -> bool {
        let trimmed = raw_input.trim();
        if !trimmed.starts_with('/') {
            return false;
        }
        let (cmd_part, rest_part) = match trimmed.find(char::is_whitespace) {
            Some(pos) => (&trimmed[..pos], trimmed[pos..].trim()),
            None => (trimmed, ""),
        };
        let cmd = cmd_part.to_ascii_lowercase();

        let clear_input = |app: &mut Self| {
            if is_home {
                app.composer.clear();
            } else {
                app.chat_input.clear();
            }
        };

        match cmd.as_str() {
            "/effort" | "/thinking" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/effort ".to_string();
                    self.slash_selected_idx = 0;
                    return true;
                }
                let resolved = crate::llm::normalize_reasoning_effort(rest_part);
                self.prefs.reasoning_effort = resolved.to_string();
                self.prefs.save();
                clear_input(self);
                let desc = crate::engine::REASONING_EFFORTS
                    .iter()
                    .find(|(id, _, _, _)| *id == resolved)
                    .map(|(_, _, badge, d)| format!("{badge} — {d}"))
                    .unwrap_or_else(|| resolved.to_string());
                self.toast(format!("Effort de réflexion : {desc}"), false);
                true
            }
            "/enhance" | "/ameliorer" | "/améliorer" => {
                let target = if is_home {
                    &mut self.composer
                } else {
                    &mut self.chat_input
                };
                if !rest_part.is_empty() {
                    *target = rest_part.to_string();
                } else {
                    target.clear();
                }
                self.trigger_enhance_prompt(is_home);
                true
            }
            "/direct" | "/live" | "/en-direct" => {
                clear_input(self);
                self.open_live_mode(true);
                true
            }
            "/voice" | "/mic" | "/dictee" | "/dictée" => {
                clear_input(self);
                self.toggle_speech(is_home);
                true
            }
            "/mode" | "/modes" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/mode ".to_string();
                    self.slash_selected_idx = 0;
                    return true;
                }
                let raw_mode = rest_part.trim().to_ascii_lowercase();
                let resolved = match raw_mode.as_str() {
                    "architect" | "architecte" | "plan" => "architect",
                    "debug" | "debugger" | "fix" => "debug",
                    "autonomous" | "autonome" | "auto" | "goal" => "autonomous",
                    "fast" | "rapide" | "quick" => "fast",
                    _ => "code",
                };
                self.prefs.agent_mode = resolved.to_string();
                self.prefs.save();
                clear_input(self);
                let badge = crate::engine::AGENT_MODES
                    .iter()
                    .find(|(id, _, _)| *id == resolved)
                    .map(|(_, b, desc)| format!("{b} — {desc}"))
                    .unwrap_or_else(|| resolved.to_string());
                self.toast(
                    format!("Mode Agent activé (System Prompt dédié) : {badge}"),
                    false,
                );
                true
            }
            "/queue" | "/q" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/queue ".to_string();
                    return true;
                }
                let msg = rest_part.to_string();
                clear_input(self);
                if let Screen::Conversation(id) = self.screen.clone() {
                    let q_non_empty = self
                        .queued_prompts
                        .get(&id)
                        .is_some_and(|v| !v.is_empty());
                    if self.engines.contains_key(&id) || q_non_empty {
                        let q = self.queued_prompts.entry(id).or_default();
                        q.push(msg);
                        let count = q.len();
                        self.toast(
                            format!("Message ajouté à la file d'attente (#{count})."),
                            false,
                        );
                    } else {
                        self.send_message(id, msg);
                    }
                } else {
                    self.toast(
                        "Ouvrez une conversation pour mettre un message en file d'attente.",
                        false,
                    );
                }
                true
            }
            "/init" => {
                clear_input(self);
                let ws = self
                    .current_conversation()
                    .and_then(|c| c.normalized_workspace())
                    .or_else(|| self.selected_workspace.as_ref().map(|w| w.path.clone()))
                    .or_else(|| {
                        if let Screen::Conversation(ref id) = self.screen {
                            Some(store::vm_sandbox_dir(id).to_string_lossy().to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| {
                        store::vm_sandbox_dir("default").to_string_lossy().to_string()
                    });
                match crate::engine::init_project_memory(std::path::Path::new(&ws)) {
                    Ok(path) => self.toast(
                        format!("Mémoire projet initialisée : {}", path.display()),
                        false,
                    ),
                    Err(err) => self.toast(err, true),
                }
                true
            }
            "/learn" | "/remember" | "/memory" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/learn ".to_string();
                    self.toast(
                        "Écrivez la règle à mémoriser après /learn puis appuyez sur Entrée.",
                        false,
                    );
                    return true;
                }
                let rule = rest_part.to_string();
                clear_input(self);
                let ws = self
                    .current_conversation()
                    .and_then(|c| c.normalized_workspace())
                    .or_else(|| self.selected_workspace.as_ref().map(|w| w.path.clone()))
                    .or_else(|| {
                        if let Screen::Conversation(ref id) = self.screen {
                            Some(store::vm_sandbox_dir(id).to_string_lossy().to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| {
                        store::vm_sandbox_dir("default").to_string_lossy().to_string()
                    });
                match crate::engine::append_project_memory(std::path::Path::new(&ws), &rule) {
                    Ok(path) => self.toast(
                        format!("Règle enregistrée dans {} ✓", path.display()),
                        false,
                    ),
                    Err(err) => self.toast(err, true),
                }
                true
            }
            "/btw" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/btw ".to_string();
                    self.toast(
                        self.tr(
                            "Type your side question after /btw and press Enter.",
                            "Écrivez votre question rapide après /btw puis appuyez sur Entrée.",
                        ),
                        false,
                    );
                    return true;
                }
                let q = rest_part.to_string();
                clear_input(self);
                self.run_btw_query(q);
                true
            }
            "/model" | "/models" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/model ".to_string();
                    self.slash_selected_idx = 0;
                    return true;
                }
                let arg = rest_part.to_string();
                clear_input(self);
                self.switch_model_from_slash(&arg);
                true
            }
            "/browser" | "/web" => {
                let arg = rest_part.to_string();
                clear_input(self);
                self.set_right_panel_open(true, true);
                self.right_panel_tab = RightPanelTab::Browser;
                if !arg.is_empty() {
                    let normalized = crate::browser::normalize_url_or_search(&arg);
                    self.browser_url_input = normalized.clone();
                    self.browser_url_synced = normalized.clone();
                    crate::browser::spawn_ui_action(
                        serde_json::json!({"action": "open", "url": normalized}),
                        self.ctx.clone(),
                    );
                }
                true
            }
            "/compact" | "/condense" => {
                clear_input(self);
                if let Screen::Conversation(conv_id) = self.screen.clone() {
                    if !self.condensing_context {
                        self.condensing_context = true;
                        let llm = self.llm.clone();
                        let prefs = self.prefs.clone();
                        let tx = self.tx.clone();
                        let ctx = self.ctx.clone();
                        self.toast(
                            self.tr(
                                "Condensing conversation context...",
                                "Compression du contexte en cours...",
                            ),
                            false,
                        );
                        std::thread::spawn(move || {
                            let res =
                                crate::engine::condense_conversation(&conv_id, &llm, &prefs);
                            deliver(&tx, &ctx, Msg::ContextCondensed(conv_id, res));
                        });
                    }
                } else {
                    self.toast(
                        self.tr(
                            "Open a conversation first to compact its context.",
                            "Ouvrez une conversation pour compacter son contexte.",
                        ),
                        false,
                    );
                }
                true
            }
            "/clear" | "/new" | "/reset" => {
                clear_input(self);
                let ws = self
                    .current_conversation()
                    .and_then(|c| c.normalized_workspace())
                    .or_else(|| self.selected_workspace.as_ref().map(|w| w.path.clone()));
                self.create_conversation(None, ws);
                self.toast(
                    self.tr("Started a new conversation.", "Nouvelle conversation créée."),
                    false,
                );
                true
            }
            "/review" | "/diff" | "/git" => {
                clear_input(self);
                self.refresh_git();
                self.set_right_panel_open(true, true);
                self.right_panel_tab = RightPanelTab::Review;
                if !rest_part.is_empty() {
                    let review_prompt = format!(
                        "Effectue une revue de code approfondie des modifications Git actuelles (`git status` et `git diff`) : {rest_part}"
                    );
                    if is_home {
                        let ws = self.selected_workspace.as_ref().map(|w| w.path.clone());
                        self.create_conversation(Some(review_prompt), ws);
                    } else if let Screen::Conversation(id) = self.screen.clone() {
                        self.send_message(id, review_prompt);
                    }
                }
                true
            }
            "/cost" | "/usage" | "/tokens" | "/status" | "/context" => {
                clear_input(self);
                self.set_right_panel_open(true, true);
                self.right_panel_tab = RightPanelTab::Overview;
                // Real cost: every call is priced with the model the provider actually served.
                let active_m = self.llm.model();
                let billed_model = if !active_m.trim().is_empty() {
                    if active_m == "deepseek-chat" || active_m == "deepseek-v3" {
                        "deepseek-v4.1".to_string()
                    } else {
                        active_m
                    }
                } else {
                    self.usage.last_model.clone()
                };
                let total_cost = self.usage.cost_usd();
                self.toast(
                    format!(
                        "Modèle: {} | Total: {} tk (In: {}, Out: {}) | {} | Coût: {:.4} $US",
                        billed_model,
                        format_number(self.usage.total_tokens),
                        format_number(self.usage.prompt_tokens),
                        format_number(self.usage.completion_tokens),
                        self.tokens_per_sec_label(),
                        total_cost
                    ),
                    false,
                );
                true
            }
            "/goal" | "/plan" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = format!("{cmd} ");
                    return true;
                }
                let goal_prompt = format!(
                    "[MODE GOAL AUTONOME & PLANIFICATION]\nObjectif : {rest_part}\n\nPlanifie chaque étape avec rigueur, exécute toutes les actions et vérifications nécessaires jusqu'à ce que l'objectif soit 100% atteint."
                );
                clear_input(self);
                self.prefs.critic_enabled = true;
                if is_home {
                    let ws = self.selected_workspace.as_ref().map(|w| w.path.clone());
                    self.create_conversation(Some(goal_prompt), ws);
                } else if let Screen::Conversation(id) = self.screen.clone() {
                    if self.engines.contains_key(&id) {
                        self.pause(id.clone());
                    }
                    self.send_message(id, goal_prompt);
                }
                true
            }
            "/forge" | "/create-skill" | "/create-mcp" | "/create-plugin" => {
                if rest_part.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = format!("{cmd} ");
                    self.toast(
                        "Décrivez le Skill, Serveur MCP ou Plugin à créer après la commande puis appuyez sur Entrée.",
                        false,
                    );
                    return true;
                }
                let target_kind = match cmd.as_str() {
                    "/create-skill" => "skill",
                    "/create-mcp" => "mcp",
                    "/create-plugin" => "plugin",
                    _ => "auto",
                };
                let forge_prompt =
                    crate::engine::build_extension_creation_prompt(target_kind, rest_part);
                clear_input(self);
                if is_home {
                    let ws = self.selected_workspace.as_ref().map(|w| w.path.clone());
                    self.create_conversation(Some(forge_prompt), ws);
                } else if let Screen::Conversation(id) = self.screen.clone() {
                    if self.engines.contains_key(&id) {
                        self.pause(id.clone());
                    }
                    self.send_message(id, forge_prompt);
                }
                true
            }
            "/skills" | "/skill" => {
                let arg = rest_part.to_string();
                clear_input(self);
                if arg.starts_with("http://") || arg.starts_with("https://") || arg.contains("github.com") {
                    self.importing_skill = true;
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let res = crate::skills::import_from_github(&arg);
                        deliver(&tx, &ctx, Msg::SkillImported(res));
                    });
                } else {
                    self.navigate_to(Screen::Customize);
                }
                true
            }
            "/github" | "/gh" | "/pull" | "/push" | "/clone" => {
                let effective_arg = if cmd == "/pull" {
                    if rest_part.is_empty() {
                        "pull".to_string()
                    } else {
                        format!("pull {rest_part}")
                    }
                } else if cmd == "/push" {
                    if rest_part.is_empty() {
                        "push".to_string()
                    } else {
                        format!("push {rest_part}")
                    }
                } else if cmd == "/clone" {
                    if rest_part.is_empty() {
                        "clone".to_string()
                    } else {
                        format!("clone {rest_part}")
                    }
                } else {
                    rest_part.to_string()
                };
                let arg_trim = effective_arg.trim();
                let arg_lower = arg_trim.to_ascii_lowercase();

                if arg_trim.is_empty() {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, true);
                    return true;
                }
                if arg_lower == "refresh" || arg_lower == "sync" || arg_lower == "--refresh" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, false);
                    return true;
                }
                if arg_lower == "pull" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github pull ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, true);
                    return true;
                }
                if arg_lower == "push" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github push ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, true);
                    return true;
                }
                if arg_lower == "clone" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github clone ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, true);
                    return true;
                }
                if arg_lower == "clone url" || arg_lower == "clone url https://github.com/" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github clone url https://github.com/".to_string();
                    self.slash_selected_idx = 0;
                    return true;
                }
                if arg_lower == "clone mes-repos" || arg_lower == "clone nos-repos" {
                    let target = if is_home {
                        &mut self.composer
                    } else {
                        &mut self.chat_input
                    };
                    *target = "/github clone mes-repos ".to_string();
                    self.slash_selected_idx = 0;
                    self.ensure_github_repos_loaded_ex(true, true);
                    return true;
                }

                // Strip subcommand prefixes (`pull`, `push`, `clone`, `url`, `mes-repos`, `nos-repos`)
                let mut target_repo = arg_trim.to_string();
                loop {
                    let low = target_repo.to_ascii_lowercase();
                    let mut stripped = false;
                    for p in ["pull ", "push ", "clone ", "url ", "mes-repos ", "nos-repos "] {
                        if low.starts_with(p) {
                            target_repo = target_repo[p.len()..].trim().to_string();
                            stripped = true;
                            break;
                        }
                    }
                    if !stripped {
                        break;
                    }
                }

                clear_input(self);
                let matched_repo = self
                    .github_remotes
                    .iter()
                    .find(|r| r.full_name.eq_ignore_ascii_case(&target_repo))
                    .cloned()
                    .or_else(|| {
                        self.github_remotes
                            .iter()
                            .find(|r| {
                                r.full_name
                                    .split('/')
                                    .nth(1)
                                    .unwrap_or(&r.full_name)
                                    .eq_ignore_ascii_case(&target_repo)
                            })
                            .cloned()
                    })
                    .or_else(|| {
                        self.github
                            .repos
                            .iter()
                            .find(|r| {
                                r.full_name.eq_ignore_ascii_case(&target_repo)
                                    || r.full_name
                                        .split('/')
                                        .nth(1)
                                        .unwrap_or(&r.full_name)
                                        .eq_ignore_ascii_case(&target_repo)
                            })
                            .map(|cfg| {
                                let owner = cfg
                                    .full_name
                                    .split('/')
                                    .next()
                                    .unwrap_or_default()
                                    .to_string();
                                crate::github::RemoteRepo {
                                    full_name: cfg.full_name.clone(),
                                    owner: owner.clone(),
                                    default_branch: cfg.default_branch.clone(),
                                    private: false,
                                    is_org: owner.eq_ignore_ascii_case("MyMasha"),
                                    can_push: true,
                                    description: String::new(),
                                    updated_at: String::new(),
                                }
                            })
                    });
                if let Some(repo) = matched_repo {
                    self.select_or_clone_github_repo(repo);
                } else {
                    let _ = self.clone_github_url(&target_repo);
                }
                true
            }
            "/stop" => {
                clear_input(self);
                if let Screen::Conversation(id) = self.screen.clone() {
                    if self.engines.contains_key(&id) {
                        self.pause(id);
                        self.toast(
                            self.tr("Agent stopped.", "Agent arrêté."),
                            false,
                        );
                    }
                }
                true
            }
            "/help" | "/?" => {
                clear_input(self);
                self.btw_question = "/help — Commandes Slash disponibles".to_string();
                self.btw_loading = false;
                self.btw_open = true;
                self.btw_answer = Some(Ok(
                    "• **/github [owner/repo | pull | refresh]** : Choisir un dépôt GitHub pour le cloner / faire un `git pull` et l'avoir à jour en local dans la conversation\n\
                     • **/forge <description>** : Créer et activer à chaud un Skill, Serveur MCP ou Plugin sans relancer l'app\n\
                     • **/create-skill <description>** : Créer et charger immédiatement un nouveau Skill (`SKILL.md`)\n\
                     • **/create-mcp <description>** : Créer et connecter à chaud un serveur MCP (stdio ou HTTP/SSE)\n\
                     • **/create-plugin <description>** : Créer et activer à chaud un Plugin complet (Skill + MCP + script)\n\
                     • **/mode <code|architect|debug|autonomous|fast>** : Changer le mode de l'agent avec son System Prompt dédié\n\
                     • **/btw <question>** : Poser une question rapide en parallèle sans interrompre la tâche en cours\n\
                     • **/model [fournisseur:modèle]** : Changer instantanément de modèle IA (ex: `/model gpt-4.1`, `/model deepseek-reasoner`)\n\
                     • **/queue <message>** : Ajouter un message dans la file d'attente pendant que l'agent travaille\n\
                     • **/init** : Initialiser la mémoire persistante du projet (`MASHFLOW.md`)\n\
                     • **/learn <règle>** : Mémoriser une règle permanente dans `MASHFLOW.md`\n\
                     • **/browser [url ou recherche]** : Ouvrir le navigateur Codex avec souris virtuelle\n\
                     • **/compact** : Compresser le contexte de la conversation via l'IA\n\
                     • **/goal <objectif>** : Lancer un objectif autonome complet avec auto-vérification\n\
                     • **/review [note]** : Ouvrir la revue Git (Diff) ou demander une revue de code\n\
                     • **/cost** : Afficher les tokens, la vitesse `tk/s` et le coût en `$`\n\
                     • **/skills [url_github]** : Gérer ou importer des skills Claude / Codex / Gemini\n\
                     • **/clear** : Créer une nouvelle conversation\n\
                     • **/stop** : Arrêter immédiatement l'agent en cours"
                        .to_string(),
                ));
                true
            }
            _ => false,
        }
    }

    pub(super) fn draw_model_selector_pill(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        left_x: f32,
        center_y: f32,
        max_width: f32,
    ) -> egui::Rect {
        let (active_prov_id, raw_model) = self.active_conversation_provider_and_model();
        let font = theme::semibold(12.0);
        let is_open = self.model_menu_open.is_some();
        let clamped_max = max_width.max(76.0);
        let display_model = truncate_str_to_px(
            ui.painter(),
            &ellipsize(&raw_model, 26),
            font.clone(),
            (clamped_max - 50.0).max(24.0),
        );
        let gal = ui.painter().layout_no_wrap(display_model, font, TEXT);
        let pill_w = (gal.size().x + 50.0).min(clamped_max);
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(left_x, center_y - 14.0),
            egui::vec2(pill_w, 28.0),
        );
        let pill_id = egui::Id::new(id_salt);
        let resp = ui
            .interact(pill_rect, pill_id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Click to switch AI model or provider",
                "Cliquer pour changer de modèle ou de fournisseur IA",
            ));
        let active_or_hover = resp.hovered() || is_open;
        ui.painter().rect_filled(
            pill_rect,
            7.0,
            if active_or_hover {
                egui::Color32::from_rgb(0x22, 0x22, 0x20)
            } else {
                egui::Color32::from_rgb(0x20, 0x20, 0x1E)
            },
        );
        ui.painter().rect_stroke(
            pill_rect,
            7.0,
            egui::Stroke::new(
                1.0,
                if is_open {
                    GOLD
                } else {
                    egui::Color32::from_rgb(0x2A, 0x2A, 0x27)
                },
            ),
            egui::StrokeKind::Inside,
        );
        theme::provider_icon(
            ui.painter(),
            &active_prov_id,
            egui::pos2(pill_rect.left() + 14.0, pill_rect.center().y),
            12.5,
            theme::provider_brand_color(&active_prov_id),
        );
        ui.painter().galley(
            egui::pos2(
                pill_rect.left() + 25.0,
                pill_rect.center().y - gal.size().y / 2.0,
            ),
            gal,
            TEXT,
        );
        ui.painter().text(
            egui::pos2(pill_rect.right() - 11.0, pill_rect.center().y),
            egui::Align2::CENTER_CENTER,
            "▾",
            egui::FontId::proportional(10.0),
            if is_open { GOLD } else { MUTED },
        );
        if resp.clicked() {
            if self.model_menu_open.is_some() {
                self.model_menu_open = None;
            } else {
                self.mode_menu_open = None;
                self.effort_menu_open = None;
                self.model_menu_open = Some(pill_rect.left_top());
                if self
                    .llm
                    .providers
                    .get(&active_prov_id)
                    .is_none_or(|e| e.cached_models.is_empty())
                {
                    self.refresh_provider_models(&active_prov_id, true);
                }
            }
        }
        let open_t = ui.ctx().animate_bool_with_time(
            egui::Id::new(("model-popup-open", id_salt)),
            self.model_menu_open.is_some(),
            0.16,
        );
        if self.model_menu_open.is_some() {
            let slide_y = (1.0 - theme::ease_out_cubic(open_t)) * 8.0;
            let popup_pos = egui::pos2(pill_rect.left(), pill_rect.top() - 8.0 + slide_y);
            let mut close_popup = false;
            let mut open_full_settings = false;
            let mut trigger_api_refresh = false;
            let mut trigger_oauth = false;
            let mut chosen_model: Option<(String, String)> = None;
            let mut switch_prov_only: Option<&'static str> = None;
            let (active_prov, active_model) = self.active_conversation_provider_and_model();
            let is_fetching = self.fetching_models_for.contains(&active_prov);

            let area = egui::Area::new(egui::Id::new(("model-selector-popup", id_salt)))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(popup_pos)
                .order(egui::Order::Foreground)
                .interactable(true)
                .constrain(true)
                .show(ui.ctx(), |pui| {
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(pui, |pui| {
                            pui.set_width(312.0);
                            pui.label(
                                egui::RichText::new(self.tr(
                                    "Providers (Gemini, Claude, GPT, DeepSeek, Kimi, MiMo…)",
                                    "Fournisseurs (Gemini, Claude, GPT, DeepSeek, Kimi, MiMo…)",
                                ))
                                .font(theme::semibold(10.5))
                                .color(DIM),
                            );
                            pui.add_space(4.0);
                            // Quick provider icon bar
                            pui.horizontal_wrapped(|pui| {
                                pui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                                for info in providers::PROVIDERS {
                                    let is_p = info.id == active_prov;
                                    let has_key = self
                                        .llm
                                        .providers
                                        .get(info.id)
                                        .is_some_and(|e| !e.api_key.trim().is_empty())
                                        || providers::is_local_provider(info.id);
                                    let (ir, i_resp) = pui.allocate_exact_size(
                                        egui::vec2(35.0, 30.0),
                                        egui::Sense::click(),
                                    );
                                    let i_resp = i_resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(info.label);
                                    let brand_col = theme::provider_brand_color(info.id);
                                    pui.painter().rect_filled(
                                        ir,
                                        6.0,
                                        if is_p {
                                            egui::Color32::from_rgb(0x25, 0x22, 0x1F)
                                        } else if i_resp.hovered() {
                                            SURFACE_RAISED
                                        } else {
                                            egui::Color32::from_rgb(0x18, 0x18, 0x16)
                                        },
                                    );
                                    pui.painter().rect_stroke(
                                        ir,
                                        6.0,
                                        egui::Stroke::new(
                                            1.0,
                                            if is_p {
                                                GOLD
                                            } else if i_resp.hovered() {
                                                brand_col
                                            } else {
                                                BORDER
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    theme::provider_icon(
                                        pui.painter(),
                                        info.id,
                                        ir.center(),
                                        13.5,
                                        brand_col,
                                    );
                                    pui.painter().circle_filled(
                                        egui::pos2(ir.right() - 5.5, ir.top() + 5.5),
                                        2.5,
                                        if has_key {
                                            SUCCESS
                                        } else {
                                            egui::Color32::from_rgb(0x45, 0x44, 0x40)
                                        },
                                    );
                                    if i_resp.clicked() {
                                        switch_prov_only = Some(info.id);
                                    }
                                }
                            });

                            pui.add_space(6.0);
                            pui.horizontal(|pui| {
                                pui.label(
                                    egui::RichText::new(self.tr(
                                        "Select Model",
                                        "Sélectionner le modèle IA",
                                    ))
                                    .font(theme::semibold(10.5))
                                    .color(DIM),
                                );
                                pui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |pui| {
                                        if is_fetching {
                                            pui.add(egui::Spinner::new().size(11.0).color(GOLD));
                                            pui.label(
                                                egui::RichText::new("API…")
                                                    .size(10.5)
                                                    .color(GOLD),
                                            );
                                            pui.ctx()
                                                .request_repaint_after(Duration::from_millis(80));
                                        } else if pui
                                            .small_button(
                                                egui::RichText::new(self.tr(
                                                    "↻ Fetch API",
                                                    "↻ Actualiser API",
                                                ))
                                                .size(10.5)
                                                .color(GOLD),
                                            )
                                            .on_hover_text(self.tr(
                                                "Fetch live model list from provider API (/v1/models)",
                                                "Récupérer la liste des modèles en direct via l'API (/v1/models)",
                                            ))
                                            .clicked()
                                        {
                                            trigger_api_refresh = true;
                                        }
                                    },
                                );
                            });
                            pui.add_space(3.0);
                            let mut models: Vec<(String, String, String)> = Vec::new();
                            let active_prov_label =
                                providers::provider(&active_prov).label.to_string();
                            for m in self.llm.available_models(&active_prov) {
                                models.push((
                                    active_prov.clone(),
                                    m,
                                    active_prov_label.clone(),
                                ));
                            }
                            for p in providers::PROVIDERS {
                                if p.id == active_prov {
                                    continue;
                                }
                                let has_key = self
                                    .llm
                                    .providers
                                    .get(p.id)
                                    .is_some_and(|e| !e.api_key.trim().is_empty())
                                    || providers::is_local_provider(p.id);
                                if has_key {
                                    for m in self.llm.available_models(p.id).into_iter().take(2) {
                                        models.push((
                                            p.id.to_string(),
                                            m,
                                            p.label.to_string(),
                                        ));
                                    }
                                }
                            }
                            egui::ScrollArea::vertical()
                                .id_salt(("model-pop-scroll", id_salt))
                                .max_height(240.0)
                                .show(pui, |pui| {
                                    for (p_id, m_name, p_label) in models {
                                        let is_sel = p_id == active_prov && m_name == active_model;
                                        let (r, r_resp) = pui.allocate_exact_size(
                                            egui::vec2(290.0, 28.0),
                                            egui::Sense::click(),
                                        );
                                        let r_resp =
                                            r_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if is_sel {
                                            pui.painter().rect_filled(
                                                r,
                                                6.0,
                                                egui::Color32::from_rgb(0x23, 0x21, 0x1F),
                                            );
                                        } else if r_resp.hovered() {
                                            pui.painter().rect_filled(r, 6.0, SURFACE_RAISED);
                                        }
                                        theme::provider_icon(
                                            pui.painter(),
                                            &p_id,
                                            egui::pos2(r.left() + 13.0, r.center().y),
                                            12.0,
                                            theme::provider_brand_color(&p_id),
                                        );
                                        pui.painter().text(
                                            egui::pos2(r.left() + 26.0, r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            ellipsize(&m_name, 28),
                                            if is_sel {
                                                theme::semibold(12.0)
                                            } else {
                                                egui::FontId::proportional(12.0)
                                            },
                                            if is_sel { TEXT } else { TEXT_SOFT },
                                        );
                                        pui.painter().text(
                                            egui::pos2(r.right() - 8.0, r.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            if is_sel { "✓" } else { &p_label },
                                            egui::FontId::proportional(10.5),
                                            if is_sel { GOLD } else { MUTED },
                                        );
                                        if r_resp.clicked() {
                                            chosen_model = Some((p_id, m_name));
                                            close_popup = true;
                                        }
                                    }
                                });
                            pui.add_space(4.0);
                            pui.separator();
                            pui.add_space(2.0);
                            let (_, auth_label_fr) =
                                providers::provider_auth_url(&active_prov);
                            let oauth_label = if self.oauth_in_progress_for.as_deref()
                                == Some(active_prov.as_str())
                            {
                                "Connexion OAuth en cours… (Cliquer pour relancer)"
                            } else {
                                auth_label_fr
                            };
                            if menu_row(pui, oauth_label, false) {
                                trigger_oauth = true;
                                if !providers::supports_browser_oauth(&active_prov)
                                    || active_prov == "claude"
                                {
                                    open_full_settings = true;
                                }
                                close_popup = true;
                            }
                            if menu_row(
                                pui,
                                &self.tr(
                                    "Configure providers & API keys…",
                                    "Configurer le modèle & la clé API…",
                                ),
                                false,
                            ) {
                                open_full_settings = true;
                                close_popup = true;
                            }
                        });
                });
            let menu_rect = area.response.rect;
            let click_outside = ui.ctx().input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        !menu_rect.expand(2.0).contains(pos)
                            && !pill_rect.expand(4.0).contains(pos)
                    })
            });
            if click_outside || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                close_popup = true;
            }
            if trigger_api_refresh {
                self.refresh_provider_models(&active_prov, false);
            }
            if let Some(p_id) = switch_prov_only {
                let m = self.llm.model_for(p_id);
                self.set_current_screen_model(p_id, &m);
                self.refresh_provider_models(p_id, true);
            }
            if let Some((p_id, m_name)) = chosen_model {
                self.set_current_screen_model(&p_id, &m_name);
                self.toast(format!("Modèle de cette conversation : {m_name}"), false);
            }
            if open_full_settings {
                self.settings_section = 0;
                self.open_settings();
            }
            if trigger_oauth {
                self.trigger_provider_oauth(&active_prov);
            }
            if close_popup {
                self.model_menu_open = None;
            }
        }
        pill_rect
    }

    pub(super) fn draw_effort_selector_pill(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        left_x: f32,
        center_y: f32,
        max_width: f32,
    ) -> egui::Rect {
        if max_width < 56.0 {
            return egui::Rect::from_min_size(egui::pos2(left_x, center_y - 14.0), egui::vec2(0.0, 28.0));
        }
        let current_effort =
            crate::llm::normalize_reasoning_effort(&self.prefs.reasoning_effort);
        let is_auto = current_effort == "auto";
        let effort_label_fr = match current_effort {
            "auto" => self.tr("Effort: Auto ⚡", "Effort : Auto ⚡"),
            "none" => self.tr("Effort: Speed", "Effort : Speed"),
            "minimal" | "low" => self.tr("Effort: Low", "Effort : Bas"),
            "medium" => self.tr("Effort: Medium", "Effort : Moyen"),
            "max" => self.tr("Effort: Max", "Effort : Max"),
            _ => self.tr("Effort: High", "Effort : Élevé"),
        };
        let is_open = self.effort_menu_open.is_some();
        let font = theme::semibold(12.0);
        let text_col = if is_open || is_auto { GOLD } else { TEXT_SOFT };
        let display_label = truncate_str_to_px(
            ui.painter(),
            &effort_label_fr,
            font.clone(),
            (max_width - 34.0).max(20.0),
        );
        let gal = ui
            .painter()
            .layout_no_wrap(display_label, font, text_col);
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(left_x, center_y - 14.0),
            egui::vec2((gal.size().x + 34.0).min(max_width), 28.0),
        );
        let pill_id = egui::Id::new(id_salt);
        let resp = ui
            .interact(pill_rect, pill_id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Reasoning effort & Auto Router (Auto: Speed -> Max · Speed · Low · Medium · High · Max)",
                "Effort de réflexion & Routeur Auto (Auto : Speed → Max · Speed · Bas · Moyen · Élevé · Max)",
            ));
        let active_or_hover = resp.hovered() || is_open;
        ui.painter().rect_filled(
            pill_rect,
            7.0,
            if active_or_hover {
                egui::Color32::from_rgb(0x22, 0x22, 0x20)
            } else {
                egui::Color32::from_rgb(0x20, 0x20, 0x1E)
            },
        );
        ui.painter().rect_stroke(
            pill_rect,
            7.0,
            egui::Stroke::new(
                1.0,
                if is_open {
                    GOLD
                } else if is_auto {
                    GOLD.gamma_multiply(0.45)
                } else {
                    egui::Color32::from_rgb(0x2A, 0x2A, 0x27)
                },
            ),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            egui::pos2(
                pill_rect.left() + 10.0,
                pill_rect.center().y - gal.size().y / 2.0,
            ),
            gal,
            text_col,
        );
        ui.painter().text(
            egui::pos2(pill_rect.right() - 11.0, pill_rect.center().y),
            egui::Align2::CENTER_CENTER,
            "▾",
            egui::FontId::proportional(10.0),
            if is_open || is_auto { GOLD } else { MUTED },
        );
        if resp.clicked() {
            if self.effort_menu_open.is_some() {
                self.effort_menu_open = None;
            } else {
                self.model_menu_open = None;
                self.mode_menu_open = None;
                self.effort_menu_open = Some(pill_rect.left_top());
            }
        }
        let open_t = ui.ctx().animate_bool_with_time(
            egui::Id::new(("effort-popup-open", id_salt)),
            self.effort_menu_open.is_some(),
            0.16,
        );
        if self.effort_menu_open.is_some() {
            let slide_y = (1.0 - theme::ease_out_cubic(open_t)) * 8.0;
            let popup_pos = egui::pos2(pill_rect.left(), pill_rect.top() - 8.0 + slide_y);
            let mut close_popup = false;
            let mut chosen_effort: Option<(&'static str, &'static str)> = None;
            let active_key = match current_effort {
                "auto" => "auto",
                "none" => "none",
                "minimal" | "low" => "low",
                "medium" => "medium",
                "max" => "max",
                _ => "high",
            };
            let effort_items: [(&'static str, &'static str, &'static str); 6] = [
                (
                    "auto",
                    "⚡ Routeur Auto (Speed → Max)",
                    "Adapte toujours le meilleur niveau de Speed à Réflexion Max",
                ),
                (
                    "none",
                    "🚀 Speed (Sans réflexion)",
                    "Réponse directe ultra-rapide sans délai de réflexion",
                ),
                (
                    "low",
                    "Bas (Rapide)",
                    "Réflexion légère et concise",
                ),
                (
                    "medium",
                    "Moyen (Équilibré)",
                    "Analyse équilibrée vitesse / profondeur",
                ),
                (
                    "high",
                    "Élevé (Approfondi)",
                    "Raisonnement détaillé étape par étape",
                ),
                (
                    "max",
                    "Max (Réflexion profonde)",
                    "Capacité de réflexion maximale pour l'architecture & le debug complexe",
                ),
            ];
            let area = egui::Area::new(egui::Id::new(("effort-selector-popup", id_salt)))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(popup_pos)
                .order(egui::Order::Foreground)
                .interactable(true)
                .constrain(true)
                .show(ui.ctx(), |pui| {
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(10.0)
                        .inner_margin(10.0)
                        .show(pui, |pui| {
                            pui.set_width(276.0);
                            pui.label(
                                egui::RichText::new(self.tr(
                                    "Reasoning effort & Auto Router",
                                    "Effort de réflexion & Routeur Auto",
                                ))
                                .font(theme::semibold(11.0))
                                .color(DIM),
                            );
                            pui.add_space(6.0);
                            for (e_id, e_label, e_sub) in effort_items {
                                let is_sel = e_id == active_key;
                                let (r, r_resp) = pui.allocate_exact_size(
                                    egui::vec2(276.0, 38.0),
                                    egui::Sense::click(),
                                );
                                let r_resp =
                                    r_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if is_sel {
                                    pui.painter().rect_filled(
                                        r,
                                        6.0,
                                        egui::Color32::from_rgb(0x23, 0x21, 0x1F),
                                    );
                                } else if r_resp.hovered() {
                                    pui.painter().rect_filled(r, 6.0, SURFACE_RAISED);
                                }
                                pui.painter().text(
                                    egui::pos2(r.left() + 10.0, r.top() + 12.0),
                                    egui::Align2::LEFT_CENTER,
                                    e_label,
                                    if is_sel || e_id == "auto" {
                                        theme::semibold(12.0)
                                    } else {
                                        egui::FontId::proportional(12.0)
                                    },
                                    if is_sel {
                                        TEXT
                                    } else if e_id == "auto" {
                                        GOLD
                                    } else {
                                        TEXT_SOFT
                                    },
                                );
                                pui.painter().text(
                                    egui::pos2(r.left() + 10.0, r.bottom() - 9.0),
                                    egui::Align2::LEFT_CENTER,
                                    e_sub,
                                    egui::FontId::proportional(10.0),
                                    DIM,
                                );
                                if is_sel {
                                    pui.painter().text(
                                        egui::pos2(r.right() - 10.0, r.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        "✓",
                                        theme::semibold(12.0),
                                        GOLD,
                                    );
                                }
                                if r_resp.clicked() {
                                    chosen_effort = Some((e_id, e_label));
                                    close_popup = true;
                                }
                            }
                        });
                });
            let menu_rect = area.response.rect;
            let click_outside = ui.ctx().input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        !menu_rect.expand(2.0).contains(pos)
                            && !pill_rect.expand(4.0).contains(pos)
                    })
            });
            if click_outside || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                close_popup = true;
            }
            if let Some((e_id, e_label)) = chosen_effort {
                self.prefs.reasoning_effort = e_id.to_string();
                self.prefs.save();
                self.toast(format!("Effort : {e_label}"), false);
            }
            if close_popup {
                self.effort_menu_open = None;
            }
        }
        pill_rect
    }

    pub(super) fn draw_prompt_enhancer_pill(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        is_home: bool,
        left_x: f32,
        center_y: f32,
        max_width: f32,
    ) -> egui::Rect {
        if max_width < 56.0 {
            return egui::Rect::from_min_size(egui::pos2(left_x, center_y - 14.0), egui::vec2(0.0, 28.0));
        }
        let enhancing = self.is_enhancing(is_home);
        let has_text = if is_home {
            !self.composer.trim().is_empty()
        } else {
            !self.chat_input.trim().is_empty()
        };
        let label = if enhancing {
            self.tr("Enhancing…", "Amélioration…")
        } else {
            self.tr("Enhance", "Améliorer")
        };
        let font = theme::semibold(12.0);
        let text_col = if enhancing {
            GOLD
        } else if has_text {
            TEXT_SOFT
        } else {
            MUTED
        };
        let display_label = truncate_str_to_px(
            ui.painter(),
            &label,
            font.clone(),
            (max_width - 34.0).max(20.0),
        );
        let gal = ui.painter().layout_no_wrap(display_label, font, text_col);
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(left_x, center_y - 14.0),
            egui::vec2((gal.size().x + 34.0).min(max_width), 28.0),
        );
        let pill_id = egui::Id::new(id_salt);
        let resp = ui
            .interact(pill_rect, pill_id, egui::Sense::click())
            .on_hover_cursor(if enhancing {
                egui::CursorIcon::Progress
            } else {
                egui::CursorIcon::PointingHand
            })
            .on_hover_text(self.tr(
                "Enhance & structure your prompt with project context (/enhance)",
                "Améliorer et enrichir votre prompt avec le contexte du projet (/enhance)",
            ));
        let hovered = resp.hovered();
        ui.painter().rect_filled(
            pill_rect,
            7.0,
            if hovered || enhancing {
                egui::Color32::from_rgb(0x24, 0x22, 0x1F)
            } else {
                egui::Color32::from_rgb(0x20, 0x20, 0x1E)
            },
        );
        ui.painter().rect_stroke(
            pill_rect,
            7.0,
            egui::Stroke::new(
                1.0,
                if enhancing || (hovered && has_text) {
                    GOLD
                } else {
                    egui::Color32::from_rgb(0x2A, 0x2A, 0x27)
                },
            ),
            egui::StrokeKind::Inside,
        );
        let icon_center = egui::pos2(pill_rect.left() + 13.0, pill_rect.center().y);
        if enhancing {
            theme::spinner(
                ui.painter(),
                icon_center,
                5.5,
                GOLD,
                ui.input(|i| i.time),
            );
            ui.ctx().request_repaint();
        } else {
            theme::sparkle_icon(
                ui.painter(),
                icon_center,
                11.0,
                if hovered || has_text { GOLD } else { MUTED },
            );
        }
        ui.painter().galley(
            egui::pos2(
                pill_rect.left() + 24.0,
                pill_rect.center().y - gal.size().y / 2.0,
            ),
            gal,
            if hovered && has_text { GOLD } else { text_col },
        );
        if resp.clicked() && !enhancing {
            self.trigger_enhance_prompt(is_home);
        }
        pill_rect
    }

    pub(super) fn draw_voice_dictation_button(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        is_home: bool,
        center: egui::Pos2,
    ) -> egui::Rect {
        let is_active = self.listening && self.listening_home == is_home;
        let stt_name = if self.prefs.live_stt_model.trim().is_empty() {
            "kyutai/stt-1b-en_fr"
        } else {
            self.prefs.live_stt_model.trim()
        };
        let mic_rect = egui::Rect::from_center_size(center, egui::vec2(30.0, 30.0));
        let resp = ui
            .interact(mic_rect, egui::Id::new(id_salt), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if is_active {
                self.tr(
                    &format!("Listening ({stt_name})… Speak now (click to transcribe)"),
                    &format!("Écoute en cours ({stt_name})… Parlez maintenant (cliquez pour transcrire)"),
                )
            } else {
                self.tr(
                    &format!("Voice dictation ({stt_name}) — Speak to turn your voice into text"),
                    &format!("Dictée vocale ({stt_name}) — Parler pour transformer votre voix en phrase"),
                )
            });
        let hover_t = theme::animate_hover(
            ui.ctx(),
            egui::Id::new(("mic-hover", id_salt)),
            resp.hovered(),
        );
        if is_active {
            let t = ui.input(|i| i.time) as f32;
            let pulse = (t * 4.5).sin() * 0.5 + 0.5;
            let pulse_radius = 15.0 + pulse * 3.5;
            ui.painter().circle_filled(
                mic_rect.center(),
                pulse_radius,
                RED.gamma_multiply(0.18 + (1.0 - pulse) * 0.14),
            );
            ui.painter().circle_filled(mic_rect.center(), 15.0, RED);
            ui.painter().rect_filled(
                egui::Rect::from_center_size(mic_rect.center(), egui::vec2(8.5, 8.5)),
                2.0,
                BASE,
            );
            ui.ctx().request_repaint();
        } else {
            let bg = theme::lerp_color(
                egui::Color32::from_rgb(0x20, 0x20, 0x1E),
                egui::Color32::from_rgb(0x28, 0x26, 0x23),
                hover_t,
            );
            let border = theme::lerp_color(
                egui::Color32::from_rgb(0x2A, 0x2A, 0x27),
                GOLD,
                hover_t,
            );
            let icon_col = theme::lerp_color(TEXT_SOFT, GOLD, hover_t);
            ui.painter().circle_filled(mic_rect.center(), 15.0, bg);
            ui.painter().circle_stroke(
                mic_rect.center(),
                15.0,
                egui::Stroke::new(1.0, border),
            );
            theme::mic(ui.painter(), mic_rect.center(), 15.0, icon_col);
        }
        if resp.clicked() {
            self.toggle_speech(is_home);
        }
        mic_rect
    }

    pub(super) fn draw_live_mode_button(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        right_x: f32,
        center_y: f32,
    ) -> egui::Rect {
        let is_live = self.live_running || self.live_mode_open;
        let label = self.tr("Direct", "Direct");
        let font = theme::semibold(11.5);
        let text_col = if self.live_running {
            RED
        } else if is_live {
            GOLD
        } else {
            TEXT_SOFT
        };
        let gal = ui.painter().layout_no_wrap(label, font, text_col);
        let pill_w = gal.size().x + 28.0;
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(right_x - pill_w, center_y - 14.0),
            egui::vec2(pill_w, 28.0),
        );
        let resp = ui
            .interact(pill_rect, egui::Id::new(id_salt), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(self.tr(
                "Live AI Mode (/direct) — Voice: gradium/phonon-40m-multilingual · Text: kyutai/stt-1b-en_fr · Reasoning: LiquidAI/LFM3-1.7B or DeepSeek",
                "Mode en Direct avec l'IA (/direct) — Voix: gradium/phonon-40m-multilingual · Texte: kyutai/stt-1b-en_fr · Raisonnement: LiquidAI/LFM3-1.7B ou DeepSeek",
            ));
        let hover_t = theme::animate_hover(
            ui.ctx(),
            egui::Id::new(("live-btn-hover", id_salt)),
            resp.hovered() || is_live,
        );
        let bg = if self.live_running {
            egui::Color32::from_rgb(0x2B, 0x16, 0x15)
        } else {
            theme::lerp_color(
                egui::Color32::from_rgb(0x20, 0x20, 0x1E),
                egui::Color32::from_rgb(0x26, 0x23, 0x1F),
                hover_t,
            )
        };
        let border = if self.live_running {
            RED
        } else {
            theme::lerp_color(
                egui::Color32::from_rgb(0x2A, 0x2A, 0x27),
                GOLD,
                hover_t,
            )
        };
        ui.painter().rect_filled(pill_rect, 14.0, bg);
        ui.painter().rect_stroke(
            pill_rect,
            14.0,
            egui::Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        let dot_center = egui::pos2(pill_rect.left() + 11.5, pill_rect.center().y);
        if self.live_running {
            let t = ui.input(|i| i.time) as f32;
            let pulse = (t * 5.0).sin() * 0.5 + 0.5;
            ui.painter().circle_filled(
                dot_center,
                4.5 + pulse * 2.5,
                RED.gamma_multiply(0.28),
            );
            ui.painter().circle_filled(dot_center, 4.0, RED);
            ui.ctx().request_repaint();
        } else {
            let dot_col = theme::lerp_color(GOLD.gamma_multiply(0.85), GOLD, hover_t);
            ui.painter().circle_stroke(dot_center, 4.2, egui::Stroke::new(1.2, dot_col));
            ui.painter().circle_filled(dot_center, 2.2, dot_col);
        }
        let fg = if resp.hovered() && !self.live_running {
            GOLD
        } else {
            text_col
        };
        ui.painter().galley(
            egui::pos2(
                pill_rect.left() + 20.0,
                pill_rect.center().y - gal.size().y / 2.0,
            ),
            gal,
            fg,
        );
        if resp.clicked() {
            if self.live_mode_open {
                self.live_mode_open = false;
            } else {
                self.open_live_mode(false);
            }
        }
        pill_rect
    }

    pub(super) fn draw_mode_selector_pill(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: &str,
        right_x: f32,
        center_y: f32,
    ) -> egui::Rect {
        let current_mode = self.prefs.agent_mode.trim();
        let (mode_id, badge, desc) = crate::engine::AGENT_MODES
            .iter()
            .copied()
            .find(|(id, _, _)| *id == current_mode)
            .unwrap_or(crate::engine::AGENT_MODES[0]);
        let short_name = match mode_id {
            "fast" => "Turbo",
            "autonomous" => "Auto",
            "architect" => "Plan",
            "debug" => "Debug",
            _ => "Code",
        };
        let is_open = self.mode_menu_open.is_some();
        let gal = ui.painter().layout_no_wrap(
            short_name.to_string(),
            egui::FontId::proportional(12.5),
            MUTED,
        );
        let pill_w = gal.size().x + 38.0;
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(right_x - pill_w, center_y - 13.0),
            egui::vec2(pill_w, 26.0),
        );
        let pill_id = egui::Id::new(id_salt);
        let resp = ui
            .interact(pill_rect, pill_id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "Mode Agent actif : {badge} ({desc})\nCliquez pour changer de mode (/mode)"
            ));
        let hover_t = theme::animate_hover(ui.ctx(), pill_id, resp.hovered() || is_open);
        if hover_t > 0.01 {
            ui.painter().rect_filled(
                pill_rect,
                6.0,
                SURFACE_RAISED.gamma_multiply(hover_t),
            );
        }
        let fg = theme::lerp_color(MUTED, TEXT, hover_t);
        theme::shield_icon(
            ui.painter(),
            egui::pos2(pill_rect.left() + 11.0, pill_rect.center().y),
            13.0,
            fg,
        );
        ui.painter().galley(
            egui::pos2(
                pill_rect.left() + 21.0,
                pill_rect.center().y - gal.size().y / 2.0,
            ),
            gal,
            fg,
        );
        theme::chevron(
            ui.painter(),
            egui::pos2(
                pill_rect.right() - 9.0,
                pill_rect.center().y + 0.5 - hover_t * 0.8,
            ),
            7.0,
            theme::lerp_color(DIM, TEXT_SOFT, hover_t),
            if is_open {
                theme::Chevron::Down
            } else {
                theme::Chevron::Up
            },
        );
        if resp.clicked() {
            if self.mode_menu_open.is_some() {
                self.mode_menu_open = None;
            } else {
                self.model_menu_open = None;
                self.effort_menu_open = None;
                self.mode_menu_open = Some(pill_rect.left_top());
            }
        }
        let open_t = ui.ctx().animate_bool_with_time(
            egui::Id::new(("mode-popup-open", id_salt)),
            self.mode_menu_open.is_some(),
            0.16,
        );
        if self.mode_menu_open.is_some() {
            let slide_y = (1.0 - theme::ease_out_cubic(open_t)) * 8.0;
            let popup_pos = egui::pos2(pill_rect.right(), pill_rect.top() - 8.0 + slide_y);
            let mut close_popup = false;
            let area = egui::Area::new(egui::Id::new(("mode-selector-popup", id_salt)))
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(popup_pos)
                .order(egui::Order::Foreground)
                .interactable(true)
                .constrain(true)
                .show(ui.ctx(), |pui| {
                    egui::Frame::NONE
                        .fill(SURFACE)
                        .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                        .corner_radius(10.0)
                        .inner_margin(8.0)
                        .show(pui, |pui| {
                            pui.set_width(340.0);
                            pui.label(
                                egui::RichText::new("Mode d'exécution de l'agent")
                                    .font(theme::semibold(11.5))
                                    .color(MUTED),
                            );
                            pui.add_space(4.0);
                            for &(m_id, m_badge, m_desc) in crate::engine::AGENT_MODES {
                                let is_sel = self.prefs.agent_mode == m_id
                                    || (self.prefs.agent_mode.is_empty() && m_id == "code");
                                let (r, r_resp) = pui.allocate_exact_size(
                                    egui::vec2(324.0, 36.0),
                                    egui::Sense::click(),
                                );
                                let r_resp = r_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let row_t = theme::animate_hover(
                                    pui.ctx(),
                                    egui::Id::new(("mode-row", m_id)),
                                    r_resp.hovered() || is_sel,
                                );
                                if row_t > 0.01 {
                                    pui.painter().rect_filled(
                                        r,
                                        6.0,
                                        SURFACE_RAISED.gamma_multiply(row_t),
                                    );
                                }
                                pui.painter().text(
                                    egui::pos2(r.left() + 8.0 + row_t * 1.5, r.top() + 11.0),
                                    egui::Align2::LEFT_CENTER,
                                    if is_sel {
                                        format!("{m_badge}  ✓")
                                    } else {
                                        m_badge.to_string()
                                    },
                                    theme::semibold(12.0),
                                    if is_sel { GOLD } else { TEXT },
                                );
                                pui.painter().text(
                                    egui::pos2(r.left() + 8.0 + row_t * 1.5, r.bottom() - 9.0),
                                    egui::Align2::LEFT_CENTER,
                                    m_desc,
                                    egui::FontId::proportional(10.5),
                                    MUTED,
                                );
                                if r_resp.clicked() {
                                    self.prefs.agent_mode = m_id.to_string();
                                    self.prefs.save();
                                    close_popup = true;
                                    self.toast(
                                        format!("Mode Agent activé : {m_badge}"),
                                        false,
                                    );
                                }
                            }
                        });
                });
            let menu_rect = area.response.rect;
            let click_outside = ui.ctx().input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        !menu_rect.expand(2.0).contains(pos)
                            && !pill_rect.expand(4.0).contains(pos)
                    })
            });
            if click_outside || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                close_popup = true;
            }
            if close_popup {
                self.mode_menu_open = None;
            }
        }
        pill_rect
    }

    pub(super) fn switch_model_from_slash(&mut self, raw_arg: &str) {
        let arg = raw_arg.trim();
        if arg.is_empty() {
            return;
        }
        if let Some((prov, model)) = arg.split_once(':') {
            let prov_id = prov.trim().to_ascii_lowercase();
            let model_str = model.trim();
            if providers::PROVIDERS.iter().any(|p| p.id == prov_id) && !model_str.is_empty() {
                let p_label = providers::provider(&prov_id).label;
                self.set_current_screen_model(&prov_id, model_str);
                self.toast(
                    format!("Modèle de cette conversation : {model_str} ({p_label})"),
                    false,
                );
                return;
            }
        }
        // Check if arg matches a known provider's popular model
        for p in providers::PROVIDERS {
            if providers::popular_models(p.id)
                .iter()
                .any(|&m| m.eq_ignore_ascii_case(arg))
            {
                let has_key = self
                    .llm
                    .providers
                    .get(p.id)
                    .is_some_and(|e| !e.api_key.trim().is_empty())
                    || providers::is_local_provider(p.id)
                    || p.id == self.llm.active;
                if has_key {
                    self.set_current_screen_model(p.id, arg);
                    self.toast(
                        format!("Modèle de cette conversation : {} ({})", arg, p.label),
                        false,
                    );
                    return;
                }
            }
        }
        // Otherwise resolve from current conversation's provider (or infer from model prefix)
        let (cur_prov, _) = self.active_conversation_provider_and_model();
        let (inferred_prov, model_id) = self.llm.resolve_provider_and_model(arg);
        let target_prov = if inferred_prov != self.llm.active || arg.contains('/') {
            inferred_prov
        } else {
            cur_prov
        };
        let p_label = providers::provider(&target_prov).label;
        self.set_current_screen_model(&target_prov, &model_id);
        self.toast(
            format!("Modèle de cette conversation : {model_id} ({p_label})"),
            false,
        );
    }

    /// Sets the active `(provider_id, model_id)` ONLY for the currently open conversation
    /// (or the Home "Nouveau chat" draft), without overwriting other conversations' models
    /// or the global default model.
    pub(super) fn set_current_screen_model(&mut self, provider_id: &str, model_id: &str) {
        let p_id = providers::provider(provider_id).id.to_string();
        let m_id = model_id.trim().to_string();
        if m_id.is_empty() {
            return;
        }
        // Auto-detect CLI/env token if the provider has no API key yet
        if self.llm.entry_mut(&p_id).api_key.trim().is_empty() {
            if let Some((token, _)) = providers::try_detect_cli_or_env_token(&p_id) {
                self.llm.entry_mut(&p_id).api_key = token;
                self.llm.save();
            }
        }
        match self.screen.clone() {
            Screen::Conversation(_) => {
                let spec = self.llm.format_conversation_model_spec(&p_id, &m_id);
                self.record_model_on_open_conversation(&spec);
            }
            Screen::Home => {
                self.home_draft_model = Some((p_id, m_id));
                self.invalidate_context_tokens();
            }
            _ => {
                let spec = self.llm.format_conversation_model_spec(&p_id, &m_id);
                self.record_model_on_open_conversation(&spec);
            }
        }
    }

    /// Records `model` as the model of the conversation currently on screen.
    ///
    /// Every model switch (composer dropdown, `/model` slash command, profile activation) must
    /// go through this: `context_limit()` reads `conversation.llm_model`, so a switch that only
    /// updated `llm.entry.model` kept showing the previous model's window — that is why a 1M
    /// context model was still reported as 128k until the app was restarted.
    pub(super) fn record_model_on_open_conversation(&mut self, model: &str) {
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        let Screen::Conversation(id) = self.screen.clone() else {
            return;
        };
        if let Some(conversation) = self.conversations.iter_mut().find(|c| c.id == id) {
            if conversation.llm_model.as_deref() == Some(model) {
                return;
            }
            conversation.llm_model = Some(model.to_string());
        } else {
            return;
        }
        let _ = store::set_conversation_model(&id, model);
        self.invalidate_context_tokens();
    }

    pub(super) fn run_btw_query(&mut self, question: String) {
        // UI-CODE-12: Cancel any previous in-flight /btw request before starting a new one.
        self.cancel_btw();
        let generation = self.btw_gen;
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.btw_cancel = Some(cancel_flag.clone());
        self.btw_question = question.clone();
        self.btw_loading = true;
        self.btw_answer = None;
        self.btw_open = true;

        let (prov_id, model_id) = self.active_conversation_provider_and_model();
        let llm = self
            .llm
            .with_conversation_model(Some(&format!("{prov_id}:{model_id}")));
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        // Gather lightweight read-only context from current conversation
        let mut context_snippet = String::new();
        for ev in self.events.iter().rev().take(8).rev() {
            let role = match ev.kind {
                ChatKind::User => "User",
                ChatKind::Assistant => "Assistant",
                ChatKind::Action | ChatKind::Observation => "Tool",
                _ => continue,
            };
            let snippet: String = ev.text.chars().take(500).collect();
            context_snippet.push_str(&format!("[{role}]: {snippet}\n"));
        }

        std::thread::spawn(move || {
            let key = match llm.api_key() {
                Some(k) => k,
                None if providers::is_local_provider(&llm.active) => String::new(),
                None => {
                    deliver(
                        &tx,
                        &ctx,
                        Msg::BtwAnswer {
                            generation,
                            result: Err("Clé API manquante dans Paramètres -> Modèle.".into()),
                        },
                    );
                    return;
                }
            };
            let base_url = llm.base_url();
            let model = llm.model();
            let sys = "You are answering a quick `/btw` (by the way) side-question from the user inside MashFlow. Answer directly, concisely, and accurately in the same language as the user, without modifying ongoing tasks.";
            let user_msg = if context_snippet.is_empty() {
                question
            } else {
                format!(
                    "Recent conversation context (read-only):\n{context_snippet}\n\nSide question (/btw):\n{question}"
                )
            };
            let messages = vec![
                serde_json::json!({"role": "system", "content": sys}),
                serde_json::json!({"role": "user", "content": user_msg}),
            ];
            let res = crate::llm::complete_streaming_with_effort(
                &base_url,
                &key,
                &model,
                &messages,
                &[],
                "none",
                &cancel_flag,
                &mut |_| {},
                &mut |_| {},
            )
            .map(|r| r.text);
            if !cancel_flag.load(Ordering::Relaxed) {
                deliver(&tx, &ctx, Msg::BtwAnswer { generation, result: res });
            }
        });
    }

    pub(super) fn draw_slash_popup_and_btw(&mut self, ui: &mut egui::Ui, is_home: bool, width: f32) {
        // 1. Draw floating `/btw` side-question card if open
        if self.btw_open {
            egui::Frame::NONE
                .fill(egui::Color32::from_rgb(0x16, 0x16, 0x16))
                .stroke(egui::Stroke::new(1.0, GOLD))
                .corner_radius(10.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.set_width((width - 32.0).max(200.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("💬 /btw · {}", ellipsize(&self.btw_question, 64)))
                                .font(theme::semibold(12.0))
                                .color(GOLD),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new("✕").size(12.0))
                                        .min_size(egui::vec2(28.0, 28.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.cancel_btw();
                                self.btw_open = false;
                            }
                            if self.btw_loading {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(self.tr("Stop", "Arrêter"))
                                                .size(11.5)
                                                .color(RED),
                                        )
                                        .min_size(egui::vec2(52.0, 28.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.cancel_btw();
                                    self.btw_answer = Some(Err(self.tr(
                                        "Cancelled.",
                                        "Annulé.",
                                    )));
                                }
                            }
                            if let Some(Ok(ref ans)) = self.btw_answer {
                                if ui
                                    .add(
                                        egui::Button::new(self.tr("Copy", "Copier"))
                                            .min_size(egui::vec2(52.0, 28.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    ui.ctx().copy_text(ans.clone());
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    if self.btw_loading {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(12.0).color(GOLD));
                            ui.label(
                                egui::RichText::new(self.tr(
                                    "Answering side question...",
                                    "Réponse rapide en cours...",
                                ))
                                .size(12.0)
                                .color(MUTED),
                            );
                        });
                        self.ctx.request_repaint_after(Duration::from_millis(80));
                    } else if let Some(ref res) = self.btw_answer {
                        match res {
                            Ok(ans) => {
                                egui::ScrollArea::vertical()
                                    .id_salt(("btw-ans-scroll", is_home))
                                    .max_height(180.0)
                                    .show(ui, |ui| {
                                        CommonMarkViewer::new().show(
                                            ui,
                                            &mut self.markdown_cache,
                                            ans,
                                        );
                                    });
                            }
                            Err(err) => {
                                ui.label(egui::RichText::new(err).size(12.0).color(RED));
                            }
                        }
                    }
                });
            ui.add_space(8.0);
        }

        // 2. Draw `/` Slash Command Autocomplete Menu if input starts with `/`
        let current_input = if is_home {
            self.composer.clone()
        } else {
            self.chat_input.clone()
        };
        let lower_trim = current_input.trim_start().to_ascii_lowercase();
        if (lower_trim == "/github"
            || lower_trim == "/gh"
            || lower_trim.starts_with("/github ")
            || lower_trim.starts_with("/gh "))
            && crate::github::is_configured(&self.github)
            && !self.github_busy
            && (self.github_remotes.is_empty()
                || self.github_last_poll.elapsed() >= std::time::Duration::from_secs(4))
        {
            self.ensure_github_repos_loaded_ex(true, true);
        }
        let items = self.matching_slash_items(&current_input);
        if items.is_empty() {
            return;
        }
        if self.slash_selected_idx >= items.len() {
            self.slash_selected_idx = 0;
        }

        // Handle Up/Down/Tab/Enter keys for slash menu navigation (works even if clicking a row unfocused TextEdit)
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
            self.slash_selected_idx = (self.slash_selected_idx + 1) % items.len();
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
            self.slash_selected_idx = if self.slash_selected_idx == 0 {
                items.len() - 1
            } else {
                self.slash_selected_idx - 1
            };
        }
        let tab_pressed = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
        let enter_pressed = if !ui.input(|i| i.modifiers.shift) && !ui.input(|i| i.modifiers.alt) {
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
        } else {
            false
        };

        let mut chosen_idx: Option<(usize, bool)> = None;
        if tab_pressed {
            chosen_idx = Some((self.slash_selected_idx, true));
        } else if enter_pressed {
            chosen_idx = Some((self.slash_selected_idx, false));
        }

        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(0x14, 0x14, 0x14))
            .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(10.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width((width - 32.0).max(220.0));
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(self.tr(
                            "⚡ Slash Commands  (↑↓ navigate · Tab complete · Enter run)",
                            "⚡ Commandes /  (↑↓ naviguer · Tab compléter · Entrée exécuter)",
                        ))
                        .size(11.0)
                        .color(MUTED),
                    );
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt(("slash-cmd-scroll", is_home))
                    .max_height(210.0)
                    .show(ui, |ui| {
                        for (idx, (cmd, badge, desc, _fill_only)) in items.iter().enumerate() {
                            let is_sel = idx == self.slash_selected_idx;
                            let row_w = ui.available_width();
                            let (r_rect, r_resp) = ui.allocate_exact_size(
                                egui::vec2(row_w, 30.0),
                                egui::Sense::click(),
                            );
                            let r_resp = r_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r_resp.hovered() {
                                self.slash_selected_idx = idx;
                            }
                            if is_sel || r_resp.hovered() {
                                ui.painter().rect_filled(
                                    r_rect,
                                    6.0,
                                    egui::Color32::from_rgb(0x20, 0x20, 0x20),
                                );
                            }
                            let cmd_color = if is_sel { GOLD } else { TEXT };
                            let cmd_gal = ui.painter().layout_no_wrap(
                                cmd.clone(),
                                theme::semibold(12.0),
                                cmd_color,
                            );
                            let cmd_w = cmd_gal.size().x;
                            ui.painter().galley(
                                egui::pos2(
                                    r_rect.left() + 10.0,
                                    r_rect.center().y - cmd_gal.size().y * 0.5,
                                ),
                                cmd_gal,
                                cmd_color,
                            );
                            let desc_x = r_rect.left() + (cmd_w + 26.0).max(170.0);
                            ui.painter().text(
                                egui::pos2(desc_x, r_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                ellipsize(desc, 58),
                                egui::FontId::proportional(11.5),
                                TEXT_SOFT,
                            );
                            let (b_fg, b_bg) = if badge.contains("🏢 ORG") {
                                (GOLD, egui::Color32::from_rgb(0x2A, 0x20, 0x12))
                            } else if badge.contains("👤 NORMAL") {
                                (
                                    egui::Color32::from_rgb(0x58, 0xA6, 0xFF),
                                    egui::Color32::from_rgb(0x13, 0x20, 0x30),
                                )
                            } else if badge.contains("🌐") {
                                (GREEN, egui::Color32::from_rgb(0x13, 0x26, 0x1B))
                            } else {
                                (GOLD, egui::Color32::from_rgb(0x1B, 0x1B, 0x1B))
                            };
                            let b_gal = ui.painter().layout_no_wrap(
                                badge.clone(),
                                egui::FontId::proportional(10.5),
                                b_fg,
                            );
                            let b_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    r_rect.right() - b_gal.size().x - 18.0,
                                    r_rect.center().y - 9.5,
                                ),
                                egui::vec2(b_gal.size().x + 12.0, 19.0),
                            );
                            ui.painter().rect_filled(b_rect, 5.0, b_bg);
                            ui.painter().galley(
                                egui::pos2(
                                    b_rect.left() + 6.0,
                                    b_rect.center().y - b_gal.size().y * 0.5,
                                ),
                                b_gal,
                                b_fg,
                            );
                            if r_resp.clicked() {
                                chosen_idx = Some((idx, false));
                            }
                        }
                    });
            });
        ui.add_space(6.0);

        if let Some((idx, force_fill)) = chosen_idx {
            let input_id = egui::Id::new(if is_home { "composer" } else { "chat-input" });
            if let Some((cmd, _, _, fill_only)) = items.get(idx) {
                if force_fill || *fill_only {
                    let next = if cmd.ends_with('/') {
                        cmd.clone()
                    } else {
                        format!("{cmd} ")
                    };
                    if is_home {
                        self.composer = next;
                    } else {
                        self.chat_input = next;
                    }
                    self.slash_selected_idx = 0;
                    ui.ctx().memory_mut(|m| m.request_focus(input_id));
                } else {
                    if !self.try_execute_slash_command(cmd, is_home) {
                        if is_home {
                            self.composer = cmd.clone();
                            self.submit();
                        } else {
                            self.chat_input = cmd.clone();
                            self.send_chat();
                        }
                    }
                    ui.ctx().memory_mut(|m| m.request_focus(input_id));
                }
            }
        }
    }

    /// Captures the exact screen-space cursor and title-bar grab ratios when pressing on the
    /// title bar, supporting non-blocking window movement and restore-from-maximized/fullscreen.
    pub(super) fn capture_title_drag_anchor(
        &self,
        ctx: &egui::Context,
        pos: egui::Pos2,
        bar_width: f32,
    ) -> TitleDragAnchor {
        let monitor = monitor_size(ctx);
        let start_pos = ctx
            .input(|i| {
                i.viewport()
                    .outer_rect
                    .or(i.viewport().inner_rect)
                    .map(|r| r.min)
            })
            .unwrap_or(egui::Pos2::ZERO);
        let screen_cursor = os_cursor_points(ctx)
            .unwrap_or_else(|| egui::pos2(start_pos.x + pos.x, start_pos.y + pos.y));
        let ratio_x = (pos.x / bar_width.max(1.0)).clamp(0.08, 0.92);
        let grab_y = pos.y.clamp(4.0, TITLEBAR_H - 4.0);
        TitleDragAnchor {
            press_local: pos,
            screen_cursor,
            start_pos,
            last_sent_pos: start_pos,
            ratio_x,
            grab_y,
            monitor_min: start_pos,
            monitor_size: monitor,
            is_moving: false,
        }
    }

    pub(super) fn draw_titlebar(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        egui::Panel::top("titlebar")
            .exact_size(TITLEBAR_H)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(BASE))
            .show(root, |ui| {
                let rect = ui.max_rect();
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    egui::Stroke::new(1.0, BORDER),
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 14.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "MashFlow",
                    egui::FontId::proportional(12.5),
                    MUTED,
                );

                let (maxed, fullscreen) = ctx.input(|i| {
                    (
                        i.viewport().maximized.unwrap_or(false),
                        i.viewport().fullscreen.unwrap_or(false),
                    )
                });
                if !maxed
                    && !fullscreen
                    && !self.pending_title_drag
                    && self.active_resize.is_none()
                    && self.title_drag_anchor.is_none()
                {
                    let cur_w = ctx.input(|i| {
                        i.viewport()
                            .outer_rect
                            .or(i.viewport().inner_rect)
                            .map(|r| r.width())
                    });
                    if let Some(w) = cur_w.filter(|&w| w > 200.0) {
                        self.last_unmaximized_width = w;
                    }
                }
                let d = 12.0;
                let gap = 9.0;
                let y = rect.center().y;
                let close = egui::Rect::from_center_size(
                    egui::pos2(rect.right() - 18.0 - 2.0 * (d + gap), y),
                    egui::vec2(d, d),
                );
                let minimize = egui::Rect::from_center_size(
                    egui::pos2(close.right() + gap + d / 2.0, y),
                    egui::vec2(d, d),
                );
                let maximize = egui::Rect::from_center_size(
                    egui::pos2(minimize.right() + gap + d / 2.0, y),
                    egui::vec2(d, d),
                );
                let mut command: Option<egui::ViewportCommand> = None;
                let lights = [
                    (close, egui::Color32::from_rgb(0xFF, 0x5F, 0x57)),
                    (minimize, egui::Color32::from_rgb(0xFE, 0xBC, 0x2E)),
                    (maximize, egui::Color32::from_rgb(0x28, 0xC8, 0x40)),
                ];
                for (index, (light_rect, color)) in lights.iter().enumerate() {
                    // Slightly larger hit area than the visible dot so the buttons stay
                    // clickable in fullscreen and on high-DPI screens.
                    let hit = light_rect.expand(4.0);
                    let resp = ui.interact(
                        hit,
                        egui::Id::new(("traffic", index)),
                        egui::Sense::click(),
                    );
                    let fill = if resp.hovered() { color.gamma_multiply(1.15) } else { *color };
                    ui.painter().circle_filled(light_rect.center(), d / 2.0, fill);
                    if resp.hovered() {
                        let glyph = match index {
                            0 => "×",
                            1 => "−",
                            _ => "＋",
                        };
                        ui.painter().text(
                            light_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            glyph,
                            egui::FontId::proportional(9.0),
                            egui::Color32::from_rgb(0x3A, 0x2A, 0x15),
                        );
                    }
                    if resp.clicked() {
                        command = Some(match index {
                            0 => egui::ViewportCommand::Close,
                            1 => egui::ViewportCommand::Minimized(true),
                            // In real fullscreen the green light restores the window,
                            // otherwise it toggles maximize.
                            _ if fullscreen => egui::ViewportCommand::Fullscreen(false),
                            _ => egui::ViewportCommand::Maximized(!maxed),
                        });
                    }
                }
                if let Some(command) = command {
                    self.pending_title_drag = false;
                    self.title_drag_anchor = None;
                    self.active_resize = None;
                    ctx.send_viewport_cmd(command);
                    return;
                }

                // Top-right Notification Bell button + unread badge
                let bell_rect = egui::Rect::from_center_size(
                    egui::pos2(close.left() - 22.0, y),
                    egui::vec2(28.0, 28.0),
                );
                let bell_resp = ui
                    .interact(
                        bell_rect,
                        egui::Id::new("titlebar-notifications-bell"),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(self.tr("Notifications", "Notifications"));
                if bell_resp.hovered() || self.notifications_open {
                    ui.painter().rect_filled(bell_rect, 6.0, SURFACE_RAISED);
                    ui.painter().rect_stroke(
                        bell_rect,
                        6.0,
                        egui::Stroke::new(
                            1.0,
                            if self.notifications_open { GOLD } else { BORDER_STRONG },
                        ),
                        egui::StrokeKind::Inside,
                    );
                }
                let unread_count = self.notifications.iter().filter(|n| n.unread).count();
                let has_unread_err = self
                    .notifications
                    .iter()
                    .any(|n| n.unread && n.error);
                theme::bell_icon(
                    ui.painter(),
                    bell_rect.center(),
                    14.5,
                    if self.notifications_open {
                        GOLD
                    } else if bell_resp.hovered() || unread_count > 0 {
                        TEXT
                    } else {
                        MUTED
                    },
                );
                if unread_count > 0 {
                    let badge_color = if has_unread_err { RED } else { GOLD };
                    let badge_pos = egui::pos2(bell_rect.right() - 5.0, bell_rect.top() + 5.0);
                    ui.painter().circle_filled(badge_pos, 5.5, BASE);
                    ui.painter().circle_filled(badge_pos, 4.2, badge_color);
                }
                if bell_resp.clicked() {
                    self.notifications_open = !self.notifications_open;
                    if self.notifications_open {
                        self.notifications_just_opened = true;
                        for item in &mut self.notifications {
                            item.unread = false;
                        }
                    }
                    return;
                }

                // Never allow title-bar dragging while a border/corner resize gesture is active.
                if self.active_resize.is_some() {
                    self.pending_title_drag = false;
                    self.title_drag_anchor = None;
                    return;
                }

                let edge_inset = if fullscreen || maxed { 0.0 } else { 7.0 };
                let drag_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + edge_inset, rect.top() + edge_inset),
                    egui::pos2(bell_rect.left() - 10.0, rect.bottom()),
                );
                let resp = ui.interact(
                    drag_rect,
                    egui::Id::new("titlebar-drag"),
                    egui::Sense::click_and_drag(),
                );
                if resp.double_clicked() {
                    self.pending_title_drag = false;
                    self.title_drag_anchor = None;
                    if fullscreen {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
                    }
                } else {
                    // IMPORTANT: Never call `Self::hit_test_resize_zone(&ctx, ...)` inside
                    // `ctx.input(|i| ...)` because `egui::Context::input` takes an exclusive
                    // write lock on `ContextImpl`, which would self-deadlock on re-entry.
                    let raw_press_pos = ctx.input(|i| {
                        if i.pointer.primary_pressed() {
                            i.pointer.interact_pos()
                        } else {
                            None
                        }
                    });
                    let press_pos = raw_press_pos.filter(|pos| {
                        self.active_resize.is_none()
                            && os_primary_mouse_down(&ctx)
                            && drag_rect.contains(*pos)
                            && Self::hit_test_resize_zone(&ctx, *pos).is_none()
                    });
                    if let Some(pos) = press_pos {
                        self.title_drag_anchor =
                            Some(self.capture_title_drag_anchor(&ctx, pos, rect.width()));
                    }

                    if self.title_drag_anchor.is_some() {
                        if !os_primary_mouse_down(&ctx) || !ctx.input(|i| i.pointer.primary_down()) {
                            self.title_drag_anchor = None;
                            self.pending_title_drag = false;
                        } else if let Some(mut anchor) = self.title_drag_anchor {
                            if Self::hit_test_resize_zone(&ctx, anchor.press_local).is_some() {
                                self.title_drag_anchor = None;
                                self.pending_title_drag = false;
                            } else if let Some(cur_screen) = os_cursor_points(&ctx) {
                                let delta = cur_screen - anchor.screen_cursor;
                                if !anchor.is_moving {
                                    if delta.length() >= 2.5 {
                                        anchor.is_moving = true;
                                        if fullscreen || maxed {
                                            if fullscreen {
                                                ctx.send_viewport_cmd(
                                                    egui::ViewportCommand::Fullscreen(false),
                                                );
                                            }
                                            if maxed {
                                                ctx.send_viewport_cmd(
                                                    egui::ViewportCommand::Maximized(false),
                                                );
                                            }
                                            let w = if self.last_unmaximized_width > 200.0
                                                && self.last_unmaximized_width
                                                    < anchor.monitor_size.x * 0.96
                                            {
                                                self.last_unmaximized_width
                                            } else {
                                                anchor.monitor_size.x * 0.72
                                            };
                                            let x = (cur_screen.x - w * anchor.ratio_x).clamp(
                                                anchor.monitor_min.x,
                                                (anchor.monitor_min.x + anchor.monitor_size.x - w)
                                                    .max(anchor.monitor_min.x),
                                            );
                                            let y = (cur_screen.y - anchor.grab_y).clamp(
                                                anchor.monitor_min.y,
                                                (anchor.monitor_min.y
                                                    + anchor.monitor_size.y
                                                    - TITLEBAR_H)
                                                    .max(anchor.monitor_min.y),
                                            );
                                            let restored_pos = egui::pos2(x, y);
                                            anchor.screen_cursor = cur_screen;
                                            anchor.start_pos = restored_pos;
                                            anchor.last_sent_pos = restored_pos;
                                            self.title_drag_anchor = Some(anchor);
                                            ctx.send_viewport_cmd(
                                                egui::ViewportCommand::OuterPosition(restored_pos),
                                            );
                                            ctx.request_repaint();
                                        } else {
                                            let next_pos = anchor.start_pos + delta;
                                            anchor.last_sent_pos = next_pos;
                                            self.title_drag_anchor = Some(anchor);
                                            ctx.send_viewport_cmd(
                                                egui::ViewportCommand::OuterPosition(next_pos),
                                            );
                                            ctx.request_repaint();
                                        }
                                    }
                                } else {
                                    let next_pos = anchor.start_pos + delta;
                                    if (next_pos - anchor.last_sent_pos).length() >= 0.5 {
                                        anchor.last_sent_pos = next_pos;
                                        self.title_drag_anchor = Some(anchor);
                                        ctx.send_viewport_cmd(
                                            egui::ViewportCommand::OuterPosition(next_pos),
                                        );
                                    }
                                    ctx.request_repaint();
                                }
                            }
                        }
                    }
                }
            });
    }

    /// Hit-tests the outer edges and corners of the borderless window for resizing.
    /// Returns `None` when the window is maximized or fullscreen, or when `pos` is inside the interior.
    pub(super) fn hit_test_resize_zone(
        ctx: &egui::Context,
        pos: egui::Pos2,
    ) -> Option<(egui::viewport::ResizeDirection, egui::CursorIcon)> {
        use egui::viewport::ResizeDirection as Dir;
        let (maximized, fullscreen, rect) = ctx.input(|i| {
            (
                i.viewport().maximized.unwrap_or(false),
                i.viewport().fullscreen.unwrap_or(false),
                i.content_rect(),
            )
        });
        if maximized || fullscreen {
            return None;
        }
        let edge = 7.0;
        let corner = 15.0;
        let left = pos.x - rect.left();
        let right = rect.right() - pos.x;
        let top = pos.y - rect.top();
        let bottom = rect.bottom() - pos.y;
        if left < 0.0 || right < 0.0 || top < 0.0 || bottom < 0.0 {
            return None;
        }
        let on_border = left < edge || right < edge || top < edge || bottom < edge;
        if !on_border {
            return None;
        }
        if left < corner && top < corner {
            Some((Dir::NorthWest, egui::CursorIcon::ResizeNwSe))
        } else if right < corner && top < corner {
            Some((Dir::NorthEast, egui::CursorIcon::ResizeNeSw))
        } else if left < corner && bottom < corner {
            Some((Dir::SouthWest, egui::CursorIcon::ResizeNeSw))
        } else if right < corner && bottom < corner {
            Some((Dir::SouthEast, egui::CursorIcon::ResizeNwSe))
        } else if top < edge {
            Some((Dir::North, egui::CursorIcon::ResizeVertical))
        } else if bottom < edge {
            Some((Dir::South, egui::CursorIcon::ResizeVertical))
        } else if left < edge {
            Some((Dir::West, egui::CursorIcon::ResizeHorizontal))
        } else {
            Some((Dir::East, egui::CursorIcon::ResizeHorizontal))
        }
    }

    /// Handles window border/corner resizing with zero delay via native `BeginResize` and
    /// hardware mouse state polling (`os_primary_mouse_down`), so releasing the mouse button
    /// stops resizing immediately without ever sticking or moving the window.
    pub(super) fn draw_resize_zones(&mut self, ctx: &egui::Context) {
        if !os_primary_mouse_down(ctx) || !ctx.input(|i| i.pointer.primary_down()) {
            self.active_resize = None;
        }

        if let Some(active) = self.active_resize {
            ctx.set_cursor_icon(active.cursor);
            return;
        }

        let Some(pos) = ctx
            .input(|i| i.pointer.latest_pos().or_else(|| i.pointer.interact_pos()))
        else {
            return;
        };
        let Some((direction, cursor)) = Self::hit_test_resize_zone(ctx, pos) else {
            return;
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) && os_primary_mouse_down(ctx) {
            self.pending_title_drag = false;
            self.title_drag_anchor = None;
            self.active_resize = Some(WindowResizeAnchor { cursor });
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }

    pub(super) fn apply_resize_cursor(&self, ctx: &egui::Context) {
        if let Some(active) = self.active_resize {
            ctx.set_cursor_icon(active.cursor);
            return;
        }
        if let Some(pos) = ctx
            .input(|i| i.pointer.latest_pos().or_else(|| i.pointer.interact_pos()))
        {
            if let Some((_, cursor)) = Self::hit_test_resize_zone(ctx, pos) {
                ctx.set_cursor_icon(cursor);
            }
        }
    }
}
