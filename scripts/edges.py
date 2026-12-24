# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Word edges in .fixtures/heard/<tag>-* against the truth: share within 20 and 50 ms, and how many are over 80 ms out."""
import json, sys
from pathlib import Path
R = Path(__file__).resolve().parent.parent / ".fixtures"
norm = lambda t: "".join(c for c in t.lower() if c.isalnum())
for f in sorted((R / "heard").glob(f"{sys.argv[1]}-*-track?.json")):
    name, k = f.stem[len(sys.argv[1]) + 1:].split("-track")
    if len(sys.argv) > 2 and name not in sys.argv[2:]: continue
    T = [w for w in json.loads((R / name / "truth.json").read_text("utf8"))["words"] if w["track"] == int(k)]
    at, off = 0, []
    for h in json.loads(f.read_text("utf8")):
        for i in range(at, min(at + 6, len(T))):
            if norm(T[i]["text"]) == norm(h["t"]) and abs(T[i]["s"] - 40 - h["s"]) < 600:
                off.append(abs(T[i]["s"] - 40 - h["s"])); at = i + 1; break
    n = len(off)
    print(f"{name}{k}: {n} words, starts within 20 ms {sum(o <= 20 for o in off) * 100 // n}%, 50 ms {sum(o <= 50 for o in off) * 100 // n}%, over 80 ms {sum(o > 80 for o in off)}")
