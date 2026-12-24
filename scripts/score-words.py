# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Scores heard words against the true ones: words found, and how far edges are off.
   python scripts/score-words.py <name>   reads .fixtures/heard/<name>-<fixture>-track<n>.json"""
import json, sys
from pathlib import Path
from importlib import import_module
import numpy as np
sys.path.insert(0, str(Path(__file__).parent)); L = import_module("align-lab")
for d, k in [("show", 0), ("show", 1), ("talk", 0), ("noisy", 0)]:
    tr = [w for w in json.load(open(L.FX / f"{d}/truth.json"))["words"] if w["track"] == k]
    he = [w for w in json.load(open(L.FX / f"heard/{sys.argv[1]}-{d}-track{k}.json", encoding="utf8")) if L.n_(w["t"])]
    m = L.match(tr, he); s, e = L.errors(tr, m, [(h["s"], h["e"]) for h in he]); q = lambda v: "/".join(f"{z:.0f}" for z in np.percentile(v, [2, 10, 50, 90, 98]))
    print(f"{d}{k} words {len(m)}/{len(tr)} start {q(s)} end {q(e)}  <=20 ms {np.mean(abs(s) <= 20):.0%} {np.mean(abs(e) <= 20):.0%}  <=50 ms {np.mean(abs(s) <= 50):.0%} {np.mean(abs(e) <= 50):.0%}", [he[y]["t"] for (x, y), a, b in zip(m, s, e) if max(abs(a), abs(b)) > 60][:8])
