# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Prototype of core/speech/align.rs, kept to tune its numbers against known word times."""
import json, re, difflib, wave, sys
from pathlib import Path
from importlib import import_module
import numpy as np
sys.path.insert(0, str(Path(__file__).parent)); T = import_module("train-sounds"); FX = T.ROOT / ".fixtures"
C = {c: i for i, c in enumerate(T.CLASSES)}; Z = np.load(FX / "sounds/net.npz"); P = [Z[f"p{i}"] for i in range(6)]; PRIOR = Z["prior"]
n_ = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
RULES = [("tion", "S @ n"), ("sion", "Sz @ n"), ("ture", "St @r r"), ("eigh", "ea"), ("ough", "ou@a fgk?"), ("augh", "oa fgk?"), ("igh", "ai"), ("tch", "S"), ("sch", "sS k?"), ("ch", "Sk"), ("sh", "S"), ("th", "Tt"), ("ph", "f"), ("wh", "wh"), ("ck", "k"), ("qu", "k wu"), ("ng", "n g?"), ("gh", "gf?"), ("sc", "s k?"), ("dg", "S"), ("cc", "k s?"), ("x", "kg sz")]
ONE = {"b": "b?", "c": "ksS", "d": "dt", "f": "fv", "g": "gS", "h": "h?", "j": "Sy", "k": "k", "l": "l?", "m": "m", "n": "n", "p": "p", "q": "k", "r": "r?", "s": "szS", "t": "tdS", "v": "vf", "w": "wuv", "z": "zsS"}
VOW = {"a": "ae@oi", "e": "ei@y", "i": "ia@y", "o": "oua@w", "u": "u@yaw", "y": "iay"}
ONES = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split(); TENS = "x x twenty thirty forty fifty sixty seventy eighty ninety".split()
def number(n):
    if n < 20: return ONES[n]
    if n < 100: return TENS[n // 10] + (ONES[n % 10] if n % 10 else "")
    if 1100 <= n < 2000 or 2010 <= n < 2100: return number(n // 100) + (number(n % 100) if n % 100 else "hundred")
    if n < 1000: return ONES[n // 100] + "hundred" + (number(n % 100) if n % 100 else "")
    return number(n // 1000) + "thousand" + (number(n % 1000) if n % 1000 else "") if n < 1000000 else ""
def units(word):
    """The sounds a spelling may stand for: [(classes, may be silent)]."""
    t = re.sub(r"\d+", lambda m: number(int(m[0])), word.lower()); t = re.sub(r"[^a-z]", "", t); out = []; i = 0
    add = lambda spec: [out.append(({C[c] for c in s.strip("?")}, s.endswith("?"))) for s in spec.split()]
    for a, b in (("kn", "n"), ("wr", "r"), ("gn", "n"), ("ps", "s")):
        if t.startswith(a): t = b + t[2:]
    if t in ("um", "umm", "uhm", "erm"): add("@ae m")
    elif t in ("uh", "er", "ah", "eh", "uhh"): add("@aeor")
    elif t in ("hm", "hmm", "mm", "mhm"): add("hm? m@")
    else:
        while i < len(t):
            for a, b in RULES:
                if t.startswith(a, i): add(b); i += len(a); break
            else:
                ch = t[i]
                if ch == "y" and i == 0 and len(t) > 1: add("yi"); i += 1
                elif ch in VOW:
                    j = i; s = set()
                    while j < len(t) and (t[j] in VOW or (t[j] == "w" and j > i)): s |= set(VOW.get(t[j], "uow")); j += 1
                    silent = j == len(t) and t[i:j] == "e" and any(q for q in out) and len(t) > 2 or t[i:] in ("ed", "es")
                    if t.startswith("one") and i == 0: add("w")
                    add("".join(sorted(s)) + ("?" if silent else "")); i = j
                else:
                    add(ONE[ch]); i += 1
                    while i < len(t) and t[i] == ch: i += 1
    return out or [(set(range(1, len(C))), False)]
def align(lp, words, K, lvl):
    adj = np.exp(lp - PRIOR * K["prior"]); st = [({0}, True, -1)]
    for i, w in enumerate(words):
        st += [(s, q, i) for s, q in units(w["t"])] + [({0}, True, -1)]
    m = len(st); n = len(lp); em = np.stack([np.log(adj[:, sorted(s)].max(1) + 1e-6) for s, _, _ in st], 1); em = np.maximum(em, K["floor"])
    skip = np.array([0 if w < 0 else (K["soft"] if q else K["hard"]) for _, q, w in st], float); wd = np.array([w for *_, w in st]); first = np.array([w >= 0 and wd[i - 1] < 0 for i, w in enumerate(wd)])
    pr = np.array([w["s"] for w in words]) / 10; best = np.full(m, -1e9); best[0] = 0; best[1] = 0; back = np.zeros((n, m), np.int8); t = np.arange(n)
    # entering a word costs more the further it is from where Whisper heard it
    pen = -np.minimum(.5 * ((t[:, None] - pr[None]) * 10 / K["sig"]) ** 2, K["cap"]); far = np.abs(t[:, None] - pr[None]) * 10 > 600; pen[far] = -60
    enter = np.where(wd >= 0, pen[:, np.maximum(wd, 0)], 0.0)
    for k in range(n):
        cand = [best + np.where(wd >= 0, K["stay"], 0)]
        cost = np.zeros(m)
        for d in (1, 2, 3, 4):
            c = np.full(m, -1e9); c[d:] = best[:-d] - cost[d:]
            prevw = np.full(m, -2); prevw[d:] = wd[:-d]; c = c + np.where((wd >= 0) & (prevw != wd), enter[k], 0)
            cand.append(c); sh = np.zeros(m); sh[d:] = skip[:-d]; cost = cost + sh
        cand = np.stack(cand); b = cand.argmax(0); back[k] = b; best = cand[b, np.arange(m)] + em[k]
    j = m - 1 if best[m - 1] >= best[m - 2] else m - 2; path = np.zeros(n, int)
    for k in range(n - 1, -1, -1): path[k] = j; j -= int(back[k, j])
    out = []; w = wd[path]
    for i in range(len(words)):
        z = np.flatnonzero(w == i); out.append((z[0] * 10 - 5, z[-1] * 10 + 5) if len(z) else (words[i]["s"], words[i]["s"] + 40))
    # Room between two words belongs to whichever word is still sounding.
    loud = lvl; low, top = np.percentile(loud, 5), np.percentile(loud, 95); line = max(low + K["up"], top - K["down"])
    for i in range(len(out)):
        a, b = out[i]; nxt = out[i + 1][0] if i + 1 < len(out) else n * 10
        e = int(b // 10)
        while e * 10 + 5 < min(nxt, b + 350) and e < n and loud[e] > line: e += 1
        out[i] = (a, max(b, min(e * 10 - 5, nxt)))
    for i in range(len(out)):
        a, b = out[i]; prv = out[i - 1][1] if i else 0; e = int(a // 10)
        while e * 10 - 5 > max(prv, a - 120) and e > 0 and loud[e] > line: e -= 1
        out[i] = (min(a, max(e * 10 + 5, prv)), b)
    return out
K0 = dict(prior=1.11, floor=-3.22, soft=1.03, hard=4.73, sig=52, cap=18, stay=0, up=1.51, down=3.45)
def load(p):
    w = wave.open(str(p)); return T.to16(np.frombuffer(w.readframes(w.getnframes()), np.int16) / 32768, 48000)
def match(truth, heard):
    a, b = [n_(w["text"]) for w in truth], [n_(w["t"]) for w in heard]
    return [(x, y) for o, i, j, k, l in difflib.SequenceMatcher(None, a, b, False).get_opcodes() if o == "equal" for x, y in zip(range(i, j), range(k, l))]
def cases():
    for d, k in [("show", 0), ("show", 1), ("talk", 0), ("noisy", 0)]:
        tr = [w for w in json.load(open(FX / f"{d}/truth.json"))["words"] if w["track"] == k]
        he = [w for w in json.load(open(FX / f"heard/base.en-{d}-track{k}.json", encoding="utf8")) if n_(w["t"])]
        yield d, k, tr, he, *(lambda L: (T.logp(P, L), L.mean(1)))(T.feats(load(FX / f"{d}/track{k}.wav")))
def errors(tr, m, al, shift=-40):
    """Distance from the gap between two words. After a pause the edge itself counts."""
    s, e = [], []
    for x, y in m:
        a, b = al[y]; S, E = tr[x]["s"] + shift, tr[x]["e"] + shift
        lo = tr[x - 1]["e"] + shift if x and tr[x]["s"] - tr[x - 1]["e"] < 130 else S - 25
        hi = tr[x + 1]["s"] + shift if x + 1 < len(tr) and tr[x + 1]["s"] - tr[x]["e"] < 130 else None
        s.append(min(a - lo, 0) or max(a - S - 10, 0))
        # Before a pause the marked end includes the full stop, so only an early cut counts.
        if hi is not None: e.append(min(b - E + 10, 0) or max(b - hi, 0))
    return np.array(s), np.array(e)
def report(K, show=True):
    tot = []
    for d, k, tr, he, lp, lvl in CASES:
        m = match(tr, he)
        for name, al in ([("raw", [(h["s"], h["e"]) for h in he])] if show else []) + [("al ", align(lp, he, K, lvl))]:
            s, e = errors(tr, m, al); q = lambda v: "/".join(f"{z:.0f}" for z in np.percentile(v, [2, 10, 50, 90, 98]))
            if show: print(d, k, name, f"start {q(s)} end {q(e)}  <=20 {np.mean(abs(s) <= 20):.0%} {np.mean(abs(e) <= 20):.0%} <=50 {np.mean(abs(s) <= 50):.0%} {np.mean(abs(e) <= 50):.0%}", "worst", [he[y]["t"] for (x, y), v in zip(m, s) if abs(v) > 60][:7] if name != "raw" else "")
        tot += [np.minimum(abs(s), 100).mean() + np.minimum(abs(e), 100).mean()]
    return float(np.mean(tot))
if __name__ == "__main__":
    CASES = list(cases()); print(report(K0)); import random; random.seed(1); import time; t0 = time.time(); best, bs = dict(K0), report(K0, False)
    while time.time() - t0 < float(sys.argv[1] if len(sys.argv) > 1 else 0):
        K = dict(best)
        for k in random.sample(["prior", "floor", "soft", "hard", "sig", "cap", "up", "down"], 2): K[k] *= np.exp(random.gauss(0, .4))
        v = report(K, False)
        if v < bs: best, bs = K, v; print(round(v, 2), {k: round(float(x), 2) for k, x in K.items()})
    if best != K0: report(best)
