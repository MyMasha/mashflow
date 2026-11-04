"""Inspecte les fenêtres Windows + UI Automation (diagnostic Figma).

    python design/_win_probe.py            # liste toutes les fenêtres visibles
    python design/_win_probe.py 11339078   # arbre UIA de la fenêtre ciblée
"""

from __future__ import annotations

import sys

from _figma_ctl import enum_top_windows, user32


def dump(hwnd: int, depth: int = 4) -> None:
    import uiautomation as auto

    root = auto.ControlFromHandle(hwnd)
    if root is None:
        print("UIA: pas de contrôle pour", hwnd)
        return
    print("UIA root:", root.ControlTypeName, repr(root.Name))

    def walk(control, level: int) -> None:
        if level > depth:
            return
        try:
            children = control.GetChildren()
        except Exception as exc:  # noqa: BLE001
            print("   " * level, "!", exc)
            return
        for child in children:
            name = (child.Name or "").replace("\n", " ")[:70]
            print("  " * level, child.ControlTypeName, repr(name),
                  child.BoundingRectangle)
            walk(child, level + 1)

    walk(root, 0)


def main(argv: list[str]) -> int:
    if argv and argv[0].isdigit():
        dump(int(argv[0]), int(argv[1]) if len(argv) > 1 else 4)
        return 0
    for hwnd, title in enum_top_windows():
        print("hwnd=%-10s pid=%-7s %r" % (
            hwnd, user32.GetWindowThreadProcessId(hwnd, None), title[:90]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
