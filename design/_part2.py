"""Mashnais — Figma design generator (part 2: screen builders)."""

from _part1 import (  # noqa: F401
    W, H, TOKENS, TYPE_SCALE, SPACING, RADII, LAYOUT,
    frame, rect, ellipse, text,
)


class Tree:
    """Accumule les noeuds et attribue des ids stables."""

    def __init__(self):
        self._n = 0
        self.nodes = []

    def add(self, n):
        self._n += 1
        n["id"] = "1:%d" % self._n
        self.nodes.append(n)
        return n

    def _id(self):
        self._n += 1
        return "1:%d" % self._n

    # ---------------------------------------------------------------- icônes
    def icon(self, x, y, s=14, color="MUTED"):
        return rect(self._id(), "icon", x, y, s, s, fill=color, radius=3)

    def toggle(self, x, y, on=True):
        track = rect(self._id(), "toggle/track", x, y, 40, 22,
                     fill="GOLD" if on else "SURFACE_HOVER", radius=11)
        knob = ellipse(self._id(), "toggle/knob", x + (22 if on else 2), y + 2, 18, 18,
                       fill="BASE" if on else "MUTED")
        return [track, knob]

    # -------------------------------------------------------------- chrome
    def titlebar(self, x0, y0):
        n = frame(self._id(), "Titlebar", x0, y0, W, LAYOUT["TITLEBAR_H"], fill="BASE_DEEP")
        n["children"] = [
            ellipse(self._id(), "traffic/close", 14, 12, 11, 11, fill="TRAFFIC_CLOSE"),
            ellipse(self._id(), "traffic/min", 32, 12, 11, 11, fill="TRAFFIC_MIN"),
            ellipse(self._id(), "traffic/max", 50, 12, 11, 11, fill="TRAFFIC_MAX"),
            text(self._id(), "window-title", "Mashnais — Agent Canvas", 500, 8, W - 1000, 20,
                 size=12.5, color="DIM", weight=500, align="CENTER"),
        ]
        return self.add(n)

    def sidebar(self, x0, y0, active="Work"):
        w = LAYOUT["SIDEBAR_W"]
        h = H - LAYOUT["TITLEBAR_H"]
        n = frame(self._id(), "Sidebar", x0, y0, w, h, fill="BASE", stroke="SURFACE_RAISED")
        kids = []

        kids.append(rect(self._id(), "logo-mark", 16, 13, 18, 18, fill="GOLD", radius=5))
        kids.append(text(self._id(), "wordmark", "Mashnais", 42, 12, 160, 22,
                         size=15, color="TEXT", weight=700))
        kids.append(rect(self._id(), "sidebar/divider", 12, 44, w - 24, 1, fill="SURFACE_RAISED"))

        y = 56.0
        for label in ("Work", "History", "Customize", "Automations"):
            selected = label == active
            row = frame(self._id(), "nav/" + label, 8, y, w - 16, LAYOUT["NAV_ROW_H"],
                        fill="SURFACE" if selected else None, radius=8)
            row["children"] = [
                self.icon(14, y + 11, 14, "GOLD" if selected else "MUTED"),
                text(self._id(), "label", label, 38, y + 8, w - 70, 20, size=13.5,
                     color="TEXT" if selected else "TEXT_SOFT", weight=600),
            ]
            kids.append(row)
            y += LAYOUT["NAV_ROW_H"] + 2

        y += 12
        kids.append(text(self._id(), "section-label", "CONVERSATIONS", 16, y, 220, 18,
                         size=10.5, color="DIM", weight=600))
        y += 24
        convs = [
            ("Refactor auth middleware", "GREEN", True),
            ("Investigate CI failure on main", "DIM", False),
            ("Add billing webhooks", "GOLD", False),
        ]
        for title, dot, current in convs:
            row = frame(self._id(), "conversation/" + title, 8, y, w - 16,
                        LAYOUT["CARD_H"], radius=6,
                        fill="SURFACE_RAISED" if current else None)
            row["children"] = [
                ellipse(self._id(), "status-dot", 16, y + 16, 6, 6, fill=dot),
                text(self._id(), "title", title, 30, y + 9, w - 52, 20, size=13,
                     color="TEXT" if current else "TEXT_SOFT",
                     weight=500 if current else 400),
            ]
            kids.append(row)
            y += LAYOUT["CARD_H"]

        kids.append(rect(self._id(), "sidebar/divider", 12, h - 66, w - 24, 1,
                         fill="SURFACE_RAISED"))
        sel = active == "Settings"
        row = frame(self._id(), "nav/Settings", 8, h - 58, w - 16, LAYOUT["NAV_ROW_H"],
                    radius=8, fill="SURFACE" if sel else None)
        row["children"] = [
            self.icon(14, h - 47, 14, "GOLD" if sel else "MUTED"),
            text(self._id(), "label", "Settings", 38, h - 51, w - 70, 20, size=13.5,
                 color="TEXT" if sel else "TEXT_SOFT", weight=600),
        ]
        kids.append(row)
        n["children"] = kids
        return self.add(n)

    def page_header(self, x, y, title, subtitle, w):
        n = frame(self._id(), "PageHeader", x, y, w, 88)
        n["children"] = [
            text(self._id(), "title", title, x, y, w, 40, size=28, weight=700),
            text(self._id(), "subtitle", subtitle, x, y + 44, w, 40, size=13, color="MUTED"),
        ]
        return self.add(n)

    def composer(self, x, y, w, placeholder="Describe an engineering task…"):
        n = frame(self._id(), "Composer", x, y, w, LAYOUT["COMPOSER_MIN_H"],
                  fill="SURFACE", stroke="BORDER", radius=LAYOUT["COMPOSER_RADIUS"])
        pill_w = 132
        kids = [
            text(self._id(), "placeholder", placeholder, 18, 16, w - 36, 24,
                 size=14, color="DIM"),
            rect(self._id(), "pill/workspace", 14, 64, pill_w, 28,
                 fill="SURFACE_RAISED", stroke="BORDER_STRONG", radius=14),
            text(self._id(), "pill/workspace-label", "Open Workspace", 30, 70, pill_w - 24, 20,
                 size=12.5, color="TEXT_SOFT", weight=500),
            rect(self._id(), "pill/plugins", 14 + pill_w + 8, 64, 96, 28,
                 fill="SURFACE_RAISED", stroke="BORDER_STRONG", radius=14),
            text(self._id(), "pill/plugins-label", "Plugins", 14 + pill_w + 30, 70, 76, 20,
                 size=12.5, color="TEXT_SOFT", weight=500),
            rect(self._id(), "button/send", w - 44, 62, 30, 30, fill="GOLD", radius=8),
        ]
        n["children"] = kids
        return self.add(n)

    # -------------------------------------------------------------- écrans
    def screen_design_system(self, x0, y0):
        n = frame(self._id(), "00 · Design System", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0)]
        kids.append(text(self._id(), "h1", "Mashnais · Design System", 48, 64, 900, 40,
                         size=28, weight=700))

        kids.append(text(self._id(), "sec/color", "Couleurs", 48, 120, 300, 24,
                         size=15, weight=600))
        names = ["BASE", "SURFACE", "SURFACE_RAISED", "BORDER", "TEXT",
                 "TEXT_SOFT", "MUTED", "GOLD", "GREEN", "RED"]
        for i, name in enumerate(names):
            x = 48 + i * 96
            kids.append(rect(self._id(), "swatch/" + name, x, 152, 84, 56,
                             fill=name, stroke="BORDER_SUBTLE", radius=8))
            kids.append(text(self._id(), "swatch-label/" + name, name, x, 214, 92, 18,
                             size=10.5, color="MUTED"))
            kids.append(text(self._id(), "swatch-value/" + name, TOKENS[name], x, 230, 92, 16,
                             size=10, color="DIM", mono=True))

        kids.append(text(self._id(), "sec/type", "Typographie", 48, 276, 300, 24,
                         size=15, weight=600))
        for i, (label, size, weight) in enumerate(TYPE_SCALE):
            kids.append(text(self._id(), "type/" + label, "%s · %g px" % (label, size),
                             48, 310 + i * 34, 640, 30, size=size, weight=weight))

        kids.append(text(self._id(), "sec/space", "Espacements", 760, 276, 300, 24,
                         size=15, weight=600))
        for i, s in enumerate(SPACING):
            x = 760 + i * 56
            kids.append(rect(self._id(), "space/%d" % s, x, 310, s, 24, fill="GOLD", radius=2))
            kids.append(text(self._id(), "space-label/%d" % s, str(s), x, 340, 48, 16,
                             size=10, color="MUTED"))

        kids.append(text(self._id(), "sec/radius", "Rayons", 760, 372, 300, 24,
                         size=15, weight=600))
        for i, r in enumerate(RADII):
            x = 760 + i * 66
            kids.append(rect(self._id(), "radius/%d" % r, x, 406, 52, 52,
                             fill="SURFACE", stroke="BORDER_STRONG", radius=r))
            kids.append(text(self._id(), "radius-label/%d" % r, str(r), x, 466, 52, 16,
                             size=10, color="MUTED"))

        kids.append(text(self._id(), "sec/layout", "Grille & layout", 48, 592, 400, 24,
                         size=15, weight=600))
        layout_rows = [
            ("Fenêtre", "%d × %d" % (LAYOUT["WINDOW_W"], LAYOUT["WINDOW_H"])),
            ("Titlebar", "%d px" % LAYOUT["TITLEBAR_H"]),
            ("Sidebar", "%d px · repliée %d px" % (LAYOUT["SIDEBAR_W"],
                                                   LAYOUT["SIDEBAR_COLLAPSED_W"])),
            ("Nav row / Card", "%d px / %d px" % (LAYOUT["NAV_ROW_H"], LAYOUT["CARD_H"])),
            ("Contenu de page", "%d px max" % LAYOUT["PAGE_MAX_W"]),
            ("Panneau droit", "%d px" % LAYOUT["RIGHT_PANEL_W"]),
            ("Composer", "radius %d px · min %d px" % (LAYOUT["COMPOSER_RADIUS"],
                                                       LAYOUT["COMPOSER_MIN_H"])),
        ]
        for i, (k, v) in enumerate(layout_rows):
            y = 626 + i * 26
            kids.append(text(self._id(), "layout-key/%d" % i, k, 48, y, 220, 22,
                             size=12.5, color="MUTED"))
            kids.append(text(self._id(), "layout-val/%d" % i, v, 280, y, 320, 22,
                             size=12.5, color="TEXT", mono=True))

        kids.append(text(self._id(), "sec/components", "Composants", 760, 592, 400, 24,
                         size=15, weight=600))
        kids.append(frame(self._id(), "cmp/button-primary", 760, 626, 168, 36,
                          fill="GOLD", radius=8))
        kids.append(text(self._id(), "cmp/button-primary/label", "New Conversation",
                         774, 636, 145, 20, size=13, color="BASE", weight=600))
        kids.append(frame(self._id(), "cmp/button-secondary", 944, 626, 140, 36,
                          fill="SURFACE", stroke="BORDER", radius=8))
        kids.append(text(self._id(), "cmp/button-secondary/label", "Cancel", 958, 636,
                         112, 20, size=13, color="TEXT_SOFT", weight=500))
        kids.append(frame(self._id(), "cmp/field", 760, 678, 324, 36,
                          fill="BASE", stroke="BORDER", radius=8))
        kids.append(text(self._id(), "cmp/field/placeholder", "Search actions, pages, settings…",
                         774, 688, 296, 20, size=13, color="DIM"))
        for i, (label, on) in enumerate((("on", True), ("off", False))):
            for k in self.toggle(760 + i * 96, 736, on):
                kids.append(k)
            kids.append(text(self._id(), "cmp/toggle-label/" + label, label,
                             760 + i * 96 + 48, 738, 40, 20, size=11.5, color="MUTED"))
        kids.append(rect(self._id(), "cmp/pill", 944, 730, 132, 28,
                         fill="SURFACE_RAISED", stroke="BORDER_STRONG", radius=14))
        kids.append(text(self._id(), "cmp/pill/label", "Open Workspace", 960, 736, 108, 20,
                         size=12.5, color="TEXT_SOFT", weight=500))

        n["children"] = kids
        return self.add(n)

    def screen_home(self, x0, y0):
        n = frame(self._id(), "01 · Home", x0, y0, W, H, fill="BASE")
        # Enfants positionnés en coordonnées locales de l'écran (convention Figma).
        kids = [self.titlebar(0.0, 0.0), self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "Work")]
        cx = LAYOUT["SIDEBAR_W"] + 120
        cw = W - LAYOUT["SIDEBAR_W"] - 240
        kids.append(text(self._id(), "h1", "What do you want to work on?", cx, 188, cw, 48,
                         size=32, weight=700))
        kids.append(text(self._id(), "subtitle",
                         "Investigate, implement, debug, test, review, or automate work "
                         "across your codebase.",
                         cx, 240, cw, 44, size=14, color="MUTED"))
        kids.append(self.composer(cx, 306, cw))
        kids.append(text(self._id(), "rail-label", "Recommended automations", cx, 452,
                         cw, 24, size=14, weight=600))
        cards = ["Review a pull request", "Fix failing checks",
                 "Triage new issues", "Write release notes"]
        for i, name in enumerate(cards):
            card = frame(self._id(), "AutomationCard/%d" % i, cx + i * 232, 486, 220, 140,
                         fill="SURFACE", radius=8)
            card["children"] = [
                ellipse(self._id(), "badge", 12, 12, 40, 40, fill="SURFACE_RAISED"),
                text(self._id(), "card-title", name, 12, 66, 196, 48, size=14, weight=600),
            ]
            kids.append(card)
        n["children"] = kids
        return self.add(n)

    def screen_history(self, x0, y0):
        n = frame(self._id(), "02 · History", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0), self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "History")]
        cx = LAYOUT["SIDEBAR_W"] + 40
        cw = W - LAYOUT["SIDEBAR_W"] - 80
        kids.append(self.page_header(cx, 56, "Conversations",
                                     "Search, reopen and archive your agent threads.", cw))
        search = frame(self._id(), "SearchField", cx, 152, cw, LAYOUT["SEARCH_H"],
                       fill="SURFACE", stroke="BORDER", radius=8)
        search["children"] = [
            text(self._id(), "placeholder", "Search conversations…", 12, 9, cw - 24, 22,
                 size=13, color="DIM"),
        ]
        kids.append(search)
        rows = [
            ("Refactor auth middleware", "acme/web · feat/auth", "Working", "GREEN"),
            ("Investigate CI failure on main", "acme/web · main", "Finished", "DIM"),
            ("Add billing webhooks", "acme/api · feat/billing", "Paused", "GOLD"),
            ("Polish onboarding screens", "acme/app · design/onboarding", "Finished", "DIM"),
        ]
        for i, (title, meta, status, dot) in enumerate(rows):
            y = 206 + i * 82
            row = frame(self._id(), "Row/" + title, cx, y, cw, 72,
                        fill="SURFACE", stroke="SURFACE_RAISED", radius=10)
            row["children"] = [
                ellipse(self._id(), "dot", 16, 32, 8, 8, fill=dot),
                text(self._id(), "title", title, 36, 14, cw - 260, 24, size=14.5, weight=600),
                text(self._id(), "meta", meta, 36, 40, cw - 260, 20, size=12.5, color="MUTED"),
                text(self._id(), "status", status, cw - 140, 26, 120, 20, size=12.5,
                     color="TEXT_SOFT", align="RIGHT"),
            ]
            kids.append(row)
        n["children"] = kids
        return self.add(n)

    def screen_conversation(self, x0, y0):
        n = frame(self._id(), "03 · Conversation", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0),
                self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "Conversations")]
        content_x = LAYOUT["SIDEBAR_W"]
        content_w = W - LAYOUT["SIDEBAR_W"] - LAYOUT["RIGHT_PANEL_W"]

        header = frame(self._id(), "ConversationHeader", content_x,
                       LAYOUT["TITLEBAR_H"], content_w,
                       LAYOUT["CONVERSATION_HEADER_H"], stroke="SURFACE_RAISED")
        header["children"] = [
            text(self._id(), "title", "Refactor auth middleware", 20, 12, 460, 24,
                 size=14, weight=600),
            rect(self._id(), "button/stop", content_w - 104, 10, 28, 28,
                 fill="SURFACE", stroke="BORDER_STRONG", radius=7),
            rect(self._id(), "button/menu", content_w - 68, 10, 28, 28,
                 fill="SURFACE", stroke="BORDER_STRONG", radius=7),
        ]
        kids.append(header)

        mx = content_x + 48
        mw = content_w - 96

        user = frame(self._id(), "Message/user", mx, 108, mw, 64,
                     fill="SURFACE_RAISED", radius=12)
        user["children"] = [
            text(self._id(), "body",
                 "Refactor the auth middleware to support refresh tokens, then add tests.",
                 16, 14, mw - 32, 44, size=13.5, color="TEXT"),
        ]
        kids.append(user)

        action = frame(self._id(), "Message/action", mx, 184, mw, 96,
                       fill="SURFACE", stroke="BORDER_SUBTLE", radius=10)
        action["children"] = [
            text(self._id(), "tool", "bash", 16, 12, 140, 20, size=12, color="GOLD",
                 weight=600),
            text(self._id(), "command", "$ cargo test -p auth", 16, 34, mw - 32, 20,
                 size=12.5, color="TEXT_SOFT", mono=True),
            text(self._id(), "output", "test result: ok. 42 passed; 0 failed", 16, 58,
                 mw - 32, 20, size=12.5, color="GREEN", mono=True),
        ]
        kids.append(action)

        assistant = frame(self._id(), "Message/assistant", mx, 292, mw, 124)
        assistant["children"] = [
            ellipse(self._id(), "avatar", 0, 4, 24, 24, fill="GOLD"),
            text(self._id(), "body",
                 "Refresh tokens are in place:\n"
                 "• rotated on every use\n"
                 "• stored hashed\n"
                 "• revoked on logout",
                 36, 0, mw - 36, 116, size=13.5, color="TEXT"),
        ]
        kids.append(assistant)
        kids.append(self.composer(mx, 826, mw, "Message assistant…"))

        panel = frame(self._id(), "RightPanel", W - LAYOUT["RIGHT_PANEL_W"],
                      LAYOUT["TITLEBAR_H"], LAYOUT["RIGHT_PANEL_W"],
                      H - LAYOUT["TITLEBAR_H"], fill="BASE", stroke="SURFACE_RAISED")
        tabs = frame(self._id(), "tabs", 0, 0, LAYOUT["RIGHT_PANEL_W"], 40)
        for i, (label, active) in enumerate([("Browser", True), ("Review", False),
                                             ("Files", False), ("Terminal", False)]):
            tabs["children"].append(
                text(self._id(), "tab/" + label, label, 16 + i * 76, 12, 72, 22,
                     size=12.5, color="TEXT" if active else "MUTED",
                     weight=600 if active else 400))
        panel["children"] = [
            tabs,
            rect(self._id(), "divider", 0, 40, LAYOUT["RIGHT_PANEL_W"], 1,
                 fill="SURFACE_RAISED"),
            text(self._id(), "context-label", "Context Window", 20, 60, 240, 20,
                 size=12, color="MUTED"),
            rect(self._id(), "context-track", 20, 86, LAYOUT["RIGHT_PANEL_W"] - 40, 6,
                 fill="SURFACE_RAISED", radius=3),
            rect(self._id(), "context-fill", 20, 86, 94, 6, fill="GOLD", radius=3),
            text(self._id(), "context-meta", "18% used · $0.42", 20, 100, 240, 20,
                 size=12, color="TEXT_SOFT"),
        ]
        kids.append(panel)
        n["children"] = kids
        return self.add(n)

    def screen_customize(self, x0, y0):
        n = frame(self._id(), "04 · Customize", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0),
                self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "Customize")]
        cx = LAYOUT["SIDEBAR_W"] + 40
        cw = W - LAYOUT["SIDEBAR_W"] - 80
        kids.append(self.page_header(cx, 56, "Customize",
                                     "Skills, plugins and the agent's built-in tools.", cw))

        kids.append(text(self._id(), "section/skills", "Skills", cx, 152, 320, 24,
                         size=14, weight=600))
        for i, name in enumerate(["claude-code/skills", "openhands/microagents",
                                  "project/.agents"]):
            card = frame(self._id(), "SkillCard/%d" % i, cx + i * 280, 184, 264, 96,
                         fill="SURFACE", stroke="SURFACE_RAISED", radius=10)
            card["children"] = [
                rect(self._id(), "icon", 14, 14, 28, 28, fill="SURFACE_RAISED", radius=8),
                text(self._id(), "name", name, 14, 54, 236, 22, size=13.5, weight=600),
            ]
            kids.append(card)

        kids.append(text(self._id(), "section/import", "Import GitHub / Folder",
                         cx + 3 * 280 + 12, 152, 264, 24, size=14, weight=600))
        drop = frame(self._id(), "ImportDropzone", cx + 3 * 280 + 12, 184, 264, 96,
                     fill="BASE", stroke="BORDER_STRONG", radius=10)
        drop["children"] = [
            text(self._id(), "hint", "Claude · Codex · Gemini", 16, 34, 232, 44,
                 size=12.5, color="MUTED"),
        ]
        kids.append(drop)

        kids.append(text(self._id(), "section/tools", "Agent built-in tools", cx, 316,
                         cw, 24, size=14, weight=600))
        tools = [("Bash", True), ("File editor", True), ("Browser", False),
                 ("Task tracker", True)]
        for i, (name, on) in enumerate(tools):
            y = 350 + i * 52
            row = frame(self._id(), "ToolRow/" + name, cx, y, cw, 44,
                        fill="SURFACE", stroke="SURFACE_RAISED", radius=8)
            row["children"] = [text(self._id(), "name", name, 16, 11, 400, 22,
                                    size=13, weight=500)]
            row["children"].extend(self.toggle(cw - 56, 11, on))
            kids.append(row)
        n["children"] = kids
        return self.add(n)

    def screen_automations(self, x0, y0):
        n = frame(self._id(), "05 · Automations", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0),
                self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "Automations")]
        cx = LAYOUT["SIDEBAR_W"] + 40
        cw = W - LAYOUT["SIDEBAR_W"] - 80
        kids.append(self.page_header(cx, 56, "Automations",
                                     "Scheduled routines, event workflows and responders.",
                                     cw))
        items = [
            ("Nightly dependency audit", "Daily · 02:00", True),
            ("Weekly release notes", "Weekly · Mon 09:00", False),
            ("PR triage", "Weekdays · 08:00", True),
            ("Docs drift check", "Custom cron · 0 6 * * 1", True),
        ]
        for i, (name, freq, on) in enumerate(items):
            y = 152 + i * 96
            row = frame(self._id(), "Automation/" + name, cx, y, cw, 84,
                        fill="SURFACE", stroke="SURFACE_RAISED", radius=10)
            row["children"] = [
                rect(self._id(), "icon", 16, 26, 32, 32, fill="SURFACE_RAISED", radius=8),
                text(self._id(), "name", name, 62, 22, 460, 24, size=14.5, weight=600),
                text(self._id(), "freq", freq, 62, 46, 340, 20, size=12.5, color="MUTED"),
            ]
            row["children"].extend(self.toggle(cw - 60, 30, on))
            kids.append(row)
        n["children"] = kids
        return self.add(n)

    def screen_settings(self, x0, y0):
        n = frame(self._id(), "06 · Settings", x0, y0, W, H, fill="BASE")
        kids = [self.titlebar(0.0, 0.0),
                self.sidebar(0.0, LAYOUT["TITLEBAR_H"], "Settings")]
        nx = LAYOUT["SIDEBAR_W"] + 32
        body_x = nx + LAYOUT["SETTINGS_NAV_W"] + 32
        cw = W - body_x - 48
        kids.append(self.page_header(nx, 56, "Settings",
                                     "Model, API key, and options for the agent.", 600))
        sections = ["Agent", "LLM", "Agent context", "Condenser", "Verification",
                    "Application", "Secrets"]
        for i, name in enumerate(sections):
            y = 152 + i * 38
            active = name == "LLM"
            row = frame(self._id(), "SettingsNav/" + name, nx, y,
                        LAYOUT["SETTINGS_NAV_W"], 34,
                        fill="SURFACE" if active else None, radius=8)
            row["children"] = [
                text(self._id(), "label", name, 12, 8, 200, 22, size=13,
                     color="TEXT" if active else "TEXT_SOFT",
                     weight=600 if active else 500),
            ]
            kids.append(row)

        cards = [
            ("LLM Settings", "Provider, model and API key used by the agent."),
            ("Execution & Behavior", "Max tool iterations per turn, automatic titles."),
            ("LLM Profiles", "Save the current configuration as a reusable profile."),
        ]
        for i, (title, desc) in enumerate(cards):
            y = 152 + i * 148
            card = frame(self._id(), "Card/" + title, body_x, y, cw, 132,
                         fill="SURFACE", stroke="BORDER", radius=10)
            card["children"] = [
                text(self._id(), "title", title, 18, 18, cw - 36, 24, size=14, weight=600),
                text(self._id(), "desc", desc, 18, 44, cw - 36, 34, size=12.5, color="MUTED"),
                rect(self._id(), "field", 18, 88, cw - 36, 34, fill="BASE",
                     stroke="BORDER", radius=8),
            ]
            kids.append(card)
        n["children"] = kids
        return self.add(n)

    def build(self):
        screens = [
            ("00 · Design System", self.screen_design_system),
            ("01 · Home", self.screen_home),
            ("02 · History", self.screen_history),
            ("03 · Conversation", self.screen_conversation),
            ("04 · Customize", self.screen_customize),
            ("05 · Automations", self.screen_automations),
            ("06 · Settings", self.screen_settings),
        ]
        boards = []
        for idx, (name, fn) in enumerate(screens):
            col = idx % 2
            rowi = idx // 2
            x = col * (W + 240.0)
            y = rowi * (H + 240.0)
            boards.append(fn(x, y))
        doc = {
            "name": "Mashnais — Design System & Screens",
            "version": "1.0",
            "generator": "Mashnais design/generator.py",
            "tokens": TOKENS,
            "typeScale": [{"name": n, "size": s, "weight": w} for n, s, w in TYPE_SCALE],
            "spacing": SPACING,
            "radii": RADII,
            "layout": LAYOUT,
            "screens": boards,
        }
        return doc


def build_doc():
    return Tree().build()
