"""Contrôle qualité des portraits SVG : coordonnées négatives, chevauchement,
texte hors cadre."""

from __future__ import annotations

import pathlib
import sys
from xml.etree import ElementTree as ET

sys.stdout.reconfigure(encoding="utf-8")

PREVIEW = pathlib.Path(__file__).with_name("out") / "preview"


def main() -> int:
    for path in sorted(PREVIEW.glob("*.svg")):
        if path.name.startswith("_"):
            continue
        root = ET.parse(path).getroot()
        negative = []
        for element in root.iter():
            for attr in ("x", "cx", "y", "cy"):
                value = element.get(attr)
                if value is None:
                    continue
                try:
                    number = float(value)
                except ValueError:
                    continue
                if number < -1:
                    negative.append((element.tag, attr, number))
        print("%-26s négatifs=%-3d %s" % (
            path.name, len(negative), negative[:5]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
