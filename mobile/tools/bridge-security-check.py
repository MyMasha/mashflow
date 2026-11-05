#!/usr/bin/env python3
"""Vérifie les gardes de sécurité du bridge sur un store temporaire.

Lance le bridge sur un port libre avec un store jetable, puis rejoue les
attaques trouvées par l'audit et vérifie qu'elles échouent :

  * traversée d'identifiant de conversation (`.`, `..`, `%2e%2e`)
  * suppression massive via `POST /api/conversations/./delete`
  * écriture d'un `meta.json` illisible (perte du titre/workspace)
  * écritures concurrentes pin/archive (JSON valide à la fin)
  * corps de requête malformé (ne doit plus taper `Enter`)
  * `HEAD` sans corps, asset manquant en 404, Host inconnu, rate-limit auth

Usage : python tools/bridge-security-check.py [--token CODE]
"""

from __future__ import annotations

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BRIDGE = ROOT / "bridge" / "bridge.py"
TOKEN = "424242"

PASS: list[str] = []
FAIL: list[str] = []


def check(name: str, condition: bool, detail: str = "") -> None:
    (PASS if condition else FAIL).append(f"{name}{(' — ' + detail) if detail and not condition else ''}")
    print(f"  {'OK  ' if condition else 'KO  '} {name}{(' — ' + detail) if detail and not condition else ''}")


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def http(base: str, path: str, method: str = "GET", body=None, headers=None, raw_body: bytes | None = None):
    url = f"{base}{path}"
    data = raw_body if raw_body is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("X-MashFlow-Token", TOKEN)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    for key, value in (headers or {}).items():
        req.add_header(key, value)
    try:
        with urllib.request.urlopen(req, timeout=20) as res:
            return res.status, res.read(), dict(res.headers)
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read(), dict(exc.headers)
    except Exception as exc:  # network level
        return 0, str(exc).encode(), {}


def seed_store(root: Path) -> None:
    conv = root / "dev_conversations" / "conv-alpha"
    (conv / "events").mkdir(parents=True)
    (conv / "meta.json").write_text(
        json.dumps({"title": "Alpha", "workspace": {"working_dir": str(root)}}), encoding="utf-8"
    )
    for index in range(3):
        (conv / "events" / f"event-{index + 1:05d}-x.json").write_text(
            json.dumps({"kind": "MessageEvent", "llm_model": "test", "index": index}), encoding="utf-8"
        )
    # index au-delà de 99999 : il n'était jamais listé avant le correctif
    (conv / "events" / "event-100000-big.json").write_text(
        json.dumps({"kind": "MessageEvent", "index": 100000}), encoding="utf-8"
    )
    # un meta.json illisible (écriture partielle du desktop)
    broken = root / "dev_conversations" / "conv-broken"
    (broken / "events").mkdir(parents=True)
    (broken / "meta.json").write_text('{"title": "Importa', encoding="utf-8")
    (root / ".trash").mkdir(exist_ok=True)


def main() -> int:
    tmp = Path(tempfile.mkdtemp(prefix="mashflow-sec-"))
    seed_store(tmp)
    port = free_port()
    env = dict(os.environ)
    env["MASHFLOW_DATA_DIR"] = str(tmp)
    proc = subprocess.Popen(
        [sys.executable, str(BRIDGE), "--port", str(port), "--host", "127.0.0.1", "--token", TOKEN],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    base = f"http://127.0.0.1:{port}"
    try:
        deadline = time.time() + 25
        while time.time() < deadline:
            status, _, _ = http(base, "/api/health")
            if status == 200:
                break
            time.sleep(0.2)
        else:
            print("bridge did not start:", proc.stdout.read() if proc.stdout else "")
            return 1

        print("Traversée d'identifiant :")
        for cid in (".", "..", "%2e%2e", "..%2f..", "conv-alpha/../.."):
            status, payload, _ = http(base, f"/api/conversations/{cid}")
            check(f"GET /api/conversations/{cid} refusé", status in (400, 403, 404), f"status={status}")
            status, payload, _ = http(base, f"/api/conversations/{cid}/delete", method="POST", body={})
            check(f"POST delete {cid} refusé", status in (400, 403, 404), f"status={status}")

        alive = (tmp / "dev_conversations").is_dir() and (tmp / "dev_conversations" / "conv-alpha").is_dir()
        check("le store est intact après les tentatives", alive)

        print("Événements :")
        status, payload, _ = http(base, "/api/conversations/conv-alpha/events?since=0&limit=10")
        data = json.loads(payload)
        check("les événements sont listés", status == 200 and data["total"] == 4, f"total={data.get('total')}")
        check("l'index au-delà de 99999 est livré", data["total"] == 4 and data["count"] == 4)
        check("le curseur `next` est fourni", data.get("next") == 4, f"next={data.get('next')}")
        status, payload, _ = http(base, "/api/conversations/inconnue/events")
        check("route inconnue = contrat identique", status == 200 and "next" in json.loads(payload))

        print("meta.json :")
        status, payload, _ = http(base, "/api/conversations/conv-broken/pin", method="POST", body={})
        check("un meta.json illisible est refusé", status == 409, f"status={status}")
        broken_meta = (tmp / "dev_conversations" / "conv-broken" / "meta.json").read_text(encoding="utf-8")
        check("le meta.json illisible n'est pas écrasé", broken_meta.startswith('{"title"'), broken_meta[:40])

        results: list[int] = []

        def toggle(kind: str) -> None:
            status, _, _ = http(base, f"/api/conversations/conv-alpha/{kind}", method="POST", body={})
            results.append(status)

        threads = [threading.Thread(target=toggle, args=("pin" if i % 2 else "archive",)) for i in range(12)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        meta_path = tmp / "dev_conversations" / "conv-alpha" / "meta.json"
        try:
            meta = json.loads(meta_path.read_text(encoding="utf-8"))
            valid = isinstance(meta, dict) and meta.get("title") == "Alpha"
        except Exception as exc:
            meta, valid = {}, False
            print("    meta.json:", exc)
        check("écritures concurrentes : JSON valide", valid, str(meta)[:60])
        check("écritures concurrentes : toutes acceptées", all(s == 200 for s in results), str(results))

        print("Requêtes malformées :")
        status, payload, _ = http(base, "/api/input/key", method="POST", raw_body=b"{bad json")
        check("JSON malformé -> 400 (aucun Enter tapé)", status == 400, f"status={status}")
        status, payload, _ = http(base, "/api/input/key", method="POST", body={})
        check("clé absente -> 400", status == 400, f"status={status}")
        if sys.platform == "win32":
            # ces deux routes touchent user32 : hors Windows elles répondent 500
            status, payload, _ = http(
                base, "/api/input/pointer", method="POST", body={"type": "explode", "x": 0.5, "y": 0.5}
            )
            check("type de pointeur inconnu -> 400", status == 400, f"status={status}")
            status, payload, _ = http(base, "/api/pc/window", method="POST", body={"action": "nuke"})
            check("action de fenêtre inconnue -> 400", status == 400, f"status={status}")
        else:
            print("  (routes d'entrée ignorées : Windows uniquement)")

        print("HTTP :")
        status, payload, headers = http(base, "/api/health", method="HEAD")
        check("HEAD sans corps", status == 200 and payload == b"", f"status={status} len={len(payload)}")
        status, payload, headers = http(base, "/js/inexistant.js")
        check("asset manquant -> 404 (pas index.html)", status == 404, f"status={status}")
        status, payload, headers = http(base, "/nimporte-quoi")
        check("route SPA inconnue -> index.html", status == 200 and b"MashFlow" in payload)
        status, payload, headers = http(base, "/api/health", headers={"Host": "evil.example.com"})
        check("Host inconnu -> 421", status == 421, f"status={status}")
        url = urllib.request.Request(f"{base}/api/conversations")
        try:
            with urllib.request.urlopen(url, timeout=10) as res:
                status = res.status
        except urllib.error.HTTPError as exc:
            status = exc.code
        check("sans code d'appairage -> 401", status == 401, f"status={status}")

        rejected = 0
        for _ in range(6):
            status, _, _ = http(base, "/api/conversations", headers={"X-MashFlow-Token": "000000"})
            if status == 401:
                rejected += 1
        check("codes faux refusés", rejected == 6, f"{rejected}/6")
        status, payload, _ = http(base, "/api/health")
        check("le vrai code passe toujours", status == 200, f"status={status}")

        status, payload, _ = http(base, "/api/health")
        body = json.loads(payload)
        check("/api/health ne fuit plus les chemins", "data_root" not in body and "app_dir" not in body)
        status, payload, _ = http(base, "/api/conversations")
        convs = json.loads(payload)
        check("/api/conversations ne fuit plus les chemins", all("path" not in c for c in convs))
    finally:
        proc.terminate()
        try:
            proc.communicate(timeout=10)
        except subprocess.TimeoutExpired:  # pragma: no cover
            proc.kill()
        shutil.rmtree(tmp, ignore_errors=True)

    print()
    print(f"{len(PASS)} vérifications OK, {len(FAIL)} en échec")
    if FAIL:
        for item in FAIL:
            print("  - " + item)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
