"""Analyse une capture d'écran : est-ce l'app MashFlow (thème sombre + accents or),
l'écran de verrouillage, ou un écran noir ?

    python tools/screen_report.py release/phone-shot.png
"""

import sys
from collections import Counter

from PIL import Image


def near(c, target, tol):
    return abs(c[0] - target[0]) <= tol and abs(c[1] - target[1]) <= tol and abs(c[2] - target[2]) <= tol


def main(path):
    im = Image.open(path).convert("RGB")
    w, h = im.size
    sample = im.resize((270, max(1, int(270 * h / w))))
    pixels = list(sample.getdata())
    n = len(pixels)

    bg = sum(1 for c in pixels if near(c, (24, 24, 24), 6))
    surface = sum(1 for c in pixels if near(c, (32, 32, 32), 5))
    gold = sum(1 for c in pixels if c[0] > 150 and c[1] > 130 and c[2] < 140 and c[0] > c[2] + 40)
    light = sum(1 for c in pixels if min(c) > 190)
    black = sum(1 for c in pixels if max(c) < 12)
    colors = len(set(pixels))

    # fractions (les seuils ci-dessous sont des proportions, pas des comptes)
    f_bg, f_surface = bg / n, surface / n
    f_gold, f_light, f_black = gold / n, light / n, black / n

    print(f"    resolution : {w}x{h}")
    print(f"    fond #181818 : {100*f_bg:5.1f} %")
    print(f"    surface #202020 : {100*f_surface:5.1f} %")
    print(f"    accents or : {100*f_gold:5.2f} %")
    print(f"    texte clair : {100*f_light:5.2f} %")
    print(f"    noir pur : {100*f_black:5.1f} %  · couleurs : {colors}")

    if f_black > 0.90:
        verdict = "ECRAN NOIR (telephone en veille / verrouille)"
    elif (f_bg + f_surface) > 0.35 and f_light > 0.0005:
        verdict = "APP MASHFLOW AFFICHEE (fond #181818/#202020 + texte)"
    else:
        verdict = "AUTRE ECRAN (verrouillage, launcher ou autre app)"
    print(f"    verdict : {verdict}")

    top = Counter(pixels).most_common(3)
    print(f"    couleurs dominantes : {top}")
    return 0 if verdict.startswith("APP MASHFLOW") else 1


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print("usage: python tools/screen_report.py <capture.png>")
        raise SystemExit(2)
    raise SystemExit(main(sys.argv[1]))
