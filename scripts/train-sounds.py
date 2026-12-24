# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Trains the small sound classifier used to place word edges (numpy only).
   python scripts/train-sounds.py   ->  src-tauri/src/core/speech/sounds.bin"""
import sys, time
from pathlib import Path
import numpy as np
ROOT = Path(__file__).resolve().parent.parent; OUT = ROOT / ".fixtures/sounds"
R, HOP, WIN, NB, CTX = 16000, 160, 400, 24, 7
# Sounds a spelling can be matched to. Close neighbours share a class.
CLASSES = ["_", "i", "e", "a", "o", "u", "@", "r", "l", "w", "y", "m", "n", "f", "v", "T", "s", "z", "S", "h", "p", "b", "t", "d", "k", "g"]
MAP = {"i": "iɪᵻ", "e": "eɛA", "a": "aæɑIW", "o": "oɔOQɒY", "u": "uʊ", "@": "əʌɜɐᵊɚ", "r": "ɹɾ", "l": "lɫ", "w": "w", "y": "j", "m": "m", "n": "nŋ", "f": "f", "v": "v", "T": "θð", "s": "s", "z": "z", "S": "ʃʒʧʤ", "h": "h", "p": "p", "b": "b", "t": "tʔT", "d": "d", "k": "k", "g": "ɡg"}
OF = {c: CLASSES.index(k) for k, v in MAP.items() for c in v}
def melbank(N=512):
    m = lambda f: 1127 * np.log(1 + f / 700); im = lambda z: 700 * (np.exp(z / 1127) - 1)
    e = im(np.linspace(m(80), m(7600), NB + 2)); f = np.arange(N // 2 + 1) * R / N
    return np.array([np.clip(np.minimum((f - e[i]) / (e[i + 1] - e[i]), (e[i + 2] - f) / (e[i + 2] - e[i + 1])), 0, None) for i in range(NB)])
MEL = melbank()
def to16(x, rate):
    X = np.fft.rfft(x); n = int(len(x) * R / rate); return np.fft.irfft(X[: n // 2 + 1], n) * n / len(x)
def feats(x):
    """Log mel energies; frame t is centred on t * 10 ms. The level is removed per clip."""
    n = len(x) // HOP + 1; x = np.concatenate([np.zeros(WIN // 2), x, np.zeros(WIN)])
    F = x[np.arange(n)[:, None] * HOP + np.arange(WIN)] * (0.5 - 0.5 * np.cos(2 * np.pi * np.arange(WIN) / WIN))
    L = np.log(np.abs(np.fft.rfft(F, 512)) ** 2 @ MEL.T + 1e-6)
    return L
def norm(L):
    top = np.percentile(L.mean(1), 90); return ((L - top) / 4).astype(np.float32)
def stack(L):
    P = np.pad(L, ((CTX, CTX), (0, 0)), "edge"); return np.concatenate([P[i : i + len(L)] for i in range(0, 2 * CTX + 1)], 1)
def data():
    clips = []
    for p in sorted(OUT.glob("part*.npy")):
        a, l, nm = np.load(p, allow_pickle=True)
        clips += [(x, y[0], np.maximum(np.round(y[1]), 1), v[0]) for x, y, v in zip(a, l, nm)]
    return clips
def frames(clip, shift, rng=None):
    wav, ph, dur, _ = clip; x = to16(wav, 24000)
    if rng is not None:
        x = x / (np.sqrt(np.mean(x**2)) + 1e-9) * 0.06
        x = x + rng.standard_normal(len(x)) * 0.06 * 10 ** (-rng.uniform(14, 55) / 20)
        t = np.arange(len(x)) / R
        if rng.random() < .3: x = x + 0.02 * rng.random() * np.sin(2 * np.pi * rng.choice([50, 60, 100, 120]) * t)
        f = np.fft.rfftfreq(len(x), 1 / R); tilt = rng.uniform(-4, 4); bump = rng.uniform(200, 5000)
        g = 10 ** ((tilt * np.log2(np.maximum(f, 60) / 1000) + rng.uniform(-8, 8) * np.exp(-np.log2(np.maximum(f, 1) / bump) ** 2)) / 20)
        x = np.fft.irfft(np.fft.rfft(x) * g, len(x))
    L = feats(x); edges = np.concatenate([[0], np.cumsum(dur)]) * 0.025 + shift
    lab = np.zeros(len(L), int); t = np.arange(len(L)) * HOP / R; last = 0
    for i, p in enumerate(ph):
        c = OF.get(p, 0 if p in "^$ ,.?!;:" else -1)
        if c < 0: c = last if p in "ːˈˌ" and p == "ː" else 0
        m = (t >= edges[i]) & (t < edges[i + 1])
        lab[m] = c
        if c: last = c
    return L, lab
def onset(clip):
    """How long before its marked start the first sound really begins."""
    wav, ph, dur, _ = clip; x = to16(wav, 24000); e = 10 * np.log10(np.convolve(x**2, np.ones(80) / 80, "same") + 1e-9)
    k = next(i for i, p in enumerate(ph) if p in OF); t = int(np.sum(dur[:k]) * 0.025 * R); on = np.argmax(e > e.max() - 32)
    return (on - t) / R, ph[k]
def forward(P, X):
    hs = [X]
    for i in range(len(P) // 2):
        X = X @ P[2 * i] + P[2 * i + 1]
        if i < len(P) // 2 - 1: X = np.maximum(X, 0)
        hs.append(X)
    return hs
def logp(P, L):
    z = forward(P, stack(norm(L)))[-1]; z = z - z.max(1, keepdims=True); return z - np.log(np.exp(z).sum(1, keepdims=True))
def train(X, Y, secs, P=None, seed=0):
    rng = np.random.default_rng(seed); D = [X.shape[1], 144, 72, len(CLASSES)]
    if P is None:
        P = []
        for a, b in zip(D, D[1:]): P += [(rng.standard_normal((a, b)) * np.sqrt(2 / a)).astype(np.float32), np.zeros(b, np.float32)]
    M = [np.zeros_like(p) for p in P]; V = [np.zeros_like(p) for p in P]; t0 = time.time(); step = 0
    while (el := time.time() - t0) < secs:
        lr = 2e-3 * (1 - el / secs) + 2e-5; ix = rng.integers(0, len(X), 768); hs = forward(P, X[ix]); z = hs[-1]
        q = np.exp(z - z.max(1, keepdims=True)); q /= q.sum(1, keepdims=True); g = q; g[np.arange(len(ix)), Y[ix]] -= 1; g /= len(ix); step += 1
        for i in range(len(P) // 2 - 1, -1, -1):
            G = [hs[i].T @ g + 1e-5 * P[2 * i], g.sum(0)]; g = g @ P[2 * i].T
            if i: g = g * (hs[i] > 0)
            for j, gr in zip((2 * i, 2 * i + 1), G):
                M[j] = .9 * M[j] + .1 * gr; V[j] = .999 * V[j] + .001 * gr**2
                P[j] = (P[j] - lr * (M[j] / (1 - .9**step)) / (np.sqrt(V[j] / (1 - .999**step)) + 1e-8)).astype(np.float32)
    return P, step
def realign(lp, ph, dur, prior, shift):
    """Best path through the known sounds, near where the generator put them."""
    seq, at = [0], [0.0]; t = 0.0
    for p, d in zip(ph, dur):
        c = OF.get(p, 0 if p in "^$ ,.?!;:" else -1)
        if c >= 0 and c != seq[-1]: seq.append(c); at.append(t + shift)
        t += d * 0.025
    if seq[-1]: seq.append(0); at.append(t)
    seq = np.array(seq); at = np.array(at) * 100; n, m = len(lp), len(seq); sc = (lp - prior * 0.6)[:, seq]
    best = np.full(m, -1e9); best[0] = 0; back = np.zeros((n, m), bool)
    for t in range(n):
        enter = np.concatenate([[-1e9], best[:-1]]) - 0.5 * ((t - at) / 8) ** 2
        # A pause that is only punctuation may be skipped in no time at all.
        back[t] = enter > best; best = np.where(back[t], enter, best) + sc[t]
    lab = np.zeros(n, int); j = m - 1
    for t in range(n - 1, -1, -1):
        lab[t] = seq[j]
        if back[t, j]: j -= 1
    return lab
if __name__ == "__main__":
    secs = float(sys.argv[1]) if len(sys.argv) > 1 else 20
    clips = data(); rng = np.random.default_rng(1); held = {"am_liam", "bf_lily"}
    def make(labels=None):
        X, Y = [], []
        for i, c in enumerate(clips):
            if c[3] in held: continue
            for k in range(1 if labels is None else 2):
                L, y = frames(c, -0.035, rng if k or labels is None else None); X.append(stack(norm(L))); Y.append(y if labels is None else labels[i])
        return np.concatenate(X), np.concatenate(Y)
    X, Y = make(); P, n = train(X, Y, secs); print("first", n, "steps", time.strftime("%X"))
    prior = np.log(np.bincount(Y, minlength=len(CLASSES)) / len(Y) + 1e-4)
    def labels():
        out = []
        for c in clips: L, _ = frames(c, -0.035); out.append(realign(logp(P, L), c[1], c[2], prior, -0.035))
        return out
    for r in range(2):
        lab = labels(); X, Y = make(lab); P, n = train(X, Y, secs * (1 + r)); print("round", r, n, "steps")
    prior = np.log(np.bincount(Y, minlength=len(CLASSES)) / len(Y) + 1e-4); lab = labels(); acc = []; sh = []
    for i, c in enumerate(clips):
        if c[3] in held:
            L, y0 = frames(c, 0, rng); acc.append(np.mean(logp(P, L).argmax(1) == lab[i]))
    print("held-out voices, sound accuracy", round(float(np.mean(acc)), 3))
    np.savez(OUT / "net.npz", prior=prior, **{f"p{i}": p for i, p in enumerate(P)})
    with open(ROOT / "src-tauri/src/core/speech/sounds.bin", "wb") as f:
        f.write(np.array([X.shape[1], P[0].shape[1], P[2].shape[1], len(CLASSES)], "<u4").tobytes()); f.write(prior.astype("<f4").tobytes())
        for p in P: f.write(p.astype("<f4").tobytes())
