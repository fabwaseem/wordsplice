# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Makes the sample episode that ships with the app, from generated speech and a
tune worked out note by note here. Run make-speech.py first.
   python scripts/make-sample.py <hear.exe>"""
import json, subprocess, sys
from pathlib import Path
import numpy as np, soundfile as sf
ROOT = Path(__file__).resolve().parent.parent; FX = ROOT / ".fixtures"; OUT = ROOT / "src-tauri/assets/sample"; OUT.mkdir(parents=True, exist_ok=True)
truth = json.load(open(FX / "show/truth.json"))["words"]; words = []
for k in (0, 1):
    x, r = sf.read(FX / f"show/track{k}.wav"); X = np.fft.rfft(x); n = len(x) // 2
    y = np.fft.irfft(X[: n // 2 + 1], n) / 2
    sf.write(OUT / f"track{k}.flac", np.clip(y, -1, 1), 24000, "PCM_16")
    mine = [{"t": w["text"], "s": max(w["s"] - 40, 0), "e": w["e"] - 40} for w in truth if w["track"] == k]
    a, b = FX / "heard/sample-in.json", FX / "heard/sample-out.json"
    json.dump(mine, open(a, "w", encoding="utf8")); subprocess.run([sys.argv[1], "refine", str(FX / f"show/track{k}.wav"), str(a), str(b)], check=True)
    words += [{"t": w["t"], "s": w["s"], "e": w["e"], "v": k, "d": [round(x, 2) for x in w["d"]]} for w in json.load(open(b, encoding="utf8"))]; a.unlink(); b.unlink()
words.sort(key=lambda w: (w["s"], w["v"]))
json.dump(words, open(OUT / "words.json", "w", encoding="utf8"), separators=(",", ":"))
R = 32000; beat = 60 / 92; total = int(R * (beat * 32 + 3)); L = np.zeros((total, 2)); t = lambda d: np.arange(int(R * d)) / R; rng = np.random.default_rng(3)
def note(at, midi, d, vol, pan, bright=1.0):
    f = 440 * 2 ** ((midi - 69) / 12); q = t(d); env = np.exp(-q * 2.6 / d) * np.minimum(q / 0.006, 1) * np.minimum((d - q) / 0.05, 1)
    y = sum(np.sin(2 * np.pi * f * h * q + 0.3 * np.sin(2 * np.pi * 4.7 * q)) * a * np.exp(-q * h * 1.3) for h, a in ((1, 1), (2, .45 * bright), (3, .18 * bright), (4, .12 * bright), (7, .03)))
    i = int(at * R); n = min(len(y), total - i); L[i : i + n] += (y * env * vol)[:n, None] * [np.cos(pan * np.pi / 2), np.sin(pan * np.pi / 2)]
def tick(at, vol, pan):
    q = t(.05); y = rng.standard_normal(len(q)) * np.exp(-q * 110) * vol; y = np.diff(y, prepend=0); i = int(at * R); L[i : i + len(y)] += y[:, None] * [1 - pan, pan]
chords = [(50, (62, 66, 69, 73)), (47, (59, 62, 66, 69)), (43, (59, 62, 66, 71)), (45, (57, 61, 64, 67))]
tune = [(0, 78), (1.5, 76), (2, 74), (3, 69), (4, 71), (5.5, 74), (6, 73), (8, 74), (9.5, 71), (10, 69), (11, 66), (12, 67), (13, 69), (14, 73), (14.5, 76)]
for rep in range(2):
    for c, (bass, ch) in enumerate(chords):
        b = (rep * 16 + c * 4) * beat
        note(b, bass, 1.6, .20, .5, .6); note(b + 2.5 * beat, bass + 7, .9, .13, .5, .6)
        for k, m in enumerate(ch): note(b + .02 * k + beat, m, 1.1, .055, .3 + .13 * k); note(b + .02 * k + 3 * beat, m, .8, .045, .3 + .13 * k)
        for k in range(8): tick(b + k * beat / 2, .05 if k % 2 else .025, .35 + .3 * (k % 2))
    for at, m in tune: note((rep * 16 + at) * beat, m + (12 if rep and at > 11 else 0), .9, .10, .42)
b = 32 * beat
for k, m in enumerate((38, 50, 62, 66, 69, 76)): note(b + .03 * k, m, 2.8, .10, .3 + .08 * k)
L /= np.abs(L).max() / .7; sf.write(OUT / "tune.flac", L, R, "PCM_16")
print({p.name: p.stat().st_size for p in OUT.iterdir()}, len(words), "words", round(total / R, 1), "s tune")
