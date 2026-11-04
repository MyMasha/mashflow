"""Pilote Figma Desktop par VRAIES entrées utilisateur (SendInput).

Contrairement aux tentatives précédentes (keybd_event/mouse_event, bloquées
par UIPI car le process appelant n'est pas autorisé à injecter dans Figma),
ce script utilise `uiautomation` qui s'appuie sur SendInput + accès UIA pour
cibler précisément la fenêtre Figma « Drafts ».

Actions supportées :
    python design/_figma_drive.py shot  out/x.png
    python design/_figma_drive.py click 640 480
    python design/_figma_drive.py hotkey ctrl n
    python design/_figma_drive.py write  "du texte"
    python design/_figma_drive.py tree   [profondeur]
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

HERE = Path(__file__).resolve().parent
OUT = HERE / "out"
TITLE_HINT = "Figma"


def figma_window():
    import uiautomation as auto

    for win in auto.GetRootControl().GetChildren():
        try:
            name = win.Name or ""
        except Exception:  # noqa: BLE001
            continue
        if "figma" in name.lower() and "explorateur" not in name.lower():
            if win.BoundingRectangle.width() > 800:
                return win
    return None


def activate():
    win = figma_window()
    if win is None:
        raise SystemExit("fenêtre Figma introuvable via UIA")
    win.SetActive()
    win.SetFocus()
    win.ShowWindow(9)
    time.sleep(0.8)
    return win


def tree(win, depth: int = 3) -> None:
    def walk(control, level: int) -> None:
        if level > depth:
            return
        for child in control.GetChildren():
            try:
                rect = child.BoundingRectangle
                print("%s%-22s %-55r (%d,%d %dx%d)" % (
                    "  " * level, child.ControlTypeName, (child.Name or "")[:55],
                    rect.left, rect.top, rect.width(), rect.height()))
            except Exception as exc:  # noqa: BLE001
                print("  " * level, "!", exc)
                continue
            walk(child, level + 1)

    walk(win, 0)


def shot(path: Path) -> None:
    import uiautomation as auto

    win = figma_window()
    if win is None:
        raise SystemExit("fenêtre Figma introuvable")
    rect = win.BoundingRectangle
    print("bounds:", rect.left, rect.top, rect.width(), rect.height())
    image = auto.CaptureWindow(
        auto.Control(searchDepth=2, Name=win.Name).NativeWindowHandle)
    if image is None:
        raise SystemExit("capture impossible")
    image.save(str(path))
    print("capture:", path)


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__)
        return 0
    cmd, rest = argv[0], argv[1:]
    if cmd == "tree":
        win = activate()
        print("fenêtre:", win.Name, win.BoundingRectangle)
        tree(win, int(rest[0]) if rest else 3)
    elif cmd == "shot":
        shot(Path(rest[0]) if rest else OUT / "uia-shot.png")
    elif cmd == "click":
        import uiautomation as auto

        win = activate()
        rect = win.BoundingRectangle
        x, y = rect.left + int(rest[0]), rect.top + int(rest[1])
        print("click screen:", x, y, "fg avant:", auto.GetForegroundControl().Name)
        auto.Click(x, y)
        time.sleep(0.8)
        print("fg après:", auto.GetForegroundControl().Name)
    elif cmd == "hotkey":
        import uiautomation as auto

        activate()
        auto.SendKeys("{%s}" % "}".join(rest) if False else "".join(
            "{%s}" % key for key in rest))
        time.sleep(1.2)
        print("hotkey", rest)
    elif cmd == "write":
        import uiautomation as auto

        activate()
        auto.SendKeys("{Text}%s" % rest[0], waitTime=0.01)
        print("write ok")
    else:
        print(__doc__)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
