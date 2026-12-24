# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Makes the speech used by the tests and the built-in sample. No microphone.

Runs in .fixtures/tts/venv (it needs kokoro-onnx, onnxruntime and soundfile, and Kokoro from
 onnx-community/Kokoro-82M-v1.0-ONNX-timestamped on huggingface.co).
Kokoro-82M (Apache 2.0) reports how long each sound lasts, so every word has a
true start and end time that did not come from a speech recogniser.
"""
import json, re, sys
from pathlib import Path
import numpy as np
import onnxruntime as ort
import soundfile as sf
from kokoro_onnx.tokenizer import Tokenizer

ROOT = Path(__file__).resolve().parent.parent
KOKORO = ROOT / ".fixtures/tts/kokoro"
RATE = 48000
FRAME = 0.025  # seconds a duration unit lasts

# (speaker, pause before in seconds, text)
SHOW = [
    (0, 0.6, "Welcome back to Small Machines, the show about things worth fixing."),
    (0, 0.5, "Today, um, I am sitting with Nora Bell, who repairs old radios for a living."),
    (1, 0.45, "Hello. Thank you for, uh, having me."),
    (0, 0.5, "So, how did you, how did you start?"),
    (1, 2.9, "My grandfather had a radio in his kitchen, and one winter it just stopped."),
    (1, 0.4, "Everyone said throw it away. Um, I opened it instead."),
    (0, 0.5, "And what did you find inside?"),
    (1, 0.6, "Dust, mostly. And a single wire, uh, hanging loose."),
    (1, 0.5, "It took me, it took me four hours to solder one wire."),
    (0, 0.4, "Four hours for one wire."),
    (1, 0.4, "Four very happy hours. When the music came back, my grandfather, um, danced with the broom."),
    (0, 3.1, "I love that. What should somebody try first, if they have never fixed anything?"),
    (1, 0.6, "Start with something that is already broken. You cannot make it worse."),
    (1, 0.5, "Unplug it, take a photograph, and, uh, keep the screws in a cup."),
    (0, 0.5, "Unplug it, take a photograph, keep the screws in a cup."),
    (1, 0.45, "That is the whole secret. The rest is patience."),
    (0, 0.6, "Nora, thank you. Next week, um, we open a sewing machine from nineteen fifty two."),
]
# A longer talk with no pauses to hide in, for measuring word times.
TALK = [
    (0, 0.4, "The quarterly report shows that revenue increased by eleven percent while costs stayed almost completely flat."),
    (0, 0.4, "We are asking every regional manager to review their hiring plans before the end of November."),
    (0, 0.4, "Our engineers rebuilt the payment system over the summer, and customers noticed the difference immediately."),
    (0, 0.4, "Please remember that all outstanding invoices need approval from two people, not one."),
    (0, 0.4, "Several readers wrote to ask about the photograph on page nine, which was taken in Iceland."),
    (0, 0.4, "Although the weather was terrible, nearly four hundred volunteers planted trees along the river."),
    (0, 0.4, "If you only have ten minutes a day, spend them listening rather than talking."),
    (0, 0.4, "Nobody expected the smallest team in the league to finish above the champions."),
]

# Written after every number in the app was settled, to measure it honestly.
FRESH = [
    (0, 0.4, "The library opened a second reading room this spring, and students filled it within a week."),
    (1, 0.5, "My sister drives a yellow van and delivers bread to seven villages before breakfast."),
    (0, 0.4, "You could hear the old elevator groan every time somebody pressed the button."),
    (1, 0.4, "Her first novel sold badly, but the second one paid for a small house near the harbour."),
    (0, 0.5, "When the storm finally passed, we walked down to the beach and counted broken boats."),
    (1, 0.4, "A good question is short, honest, and a little bit uncomfortable."),
    (0, 0.4, "The mayor promised cleaner buses, safer crossings, and more trees along the main road."),
    (1, 0.5, "Doctors usually recommend a short walk after dinner instead of another cup of coffee."),
    (0, 0.4, "Nobody told the new teacher that the clock in room twelve was always wrong."),
    (1, 0.4, "We recorded this conversation in an empty theatre on a very cold Tuesday."),
    (0, 0.5, "It turns out that bees can recognise human faces, although nobody knows why they bother."),
    (1, 0.4, "Keep your receipts, read the contract twice, and never sign anything on a Friday."),
]


class Voice:
    def __init__(self):
        self.s = ort.InferenceSession(str(KOKORO / "model_fp16.onnx"))
        self.t = Tokenizer()

    def say(self, text, voice, speed=1.0):
        words = text.split()
        ph = self.t.phonemize(text, "en-us").split()
        if len(ph) != len(words):  # the phonemiser joined two words
            ph = [self.t.phonemize(w, "en-us").strip() for w in words]
        ids, owner = [], []
        for i, p in enumerate(ph):
            for tok in self.t.tokenize(p + (" " if i + 1 < len(ph) else "")):
                ids.append(tok); owner.append(i)
        styles = np.fromfile(KOKORO / f"voices/{voice}.bin", np.float32).reshape(-1, 1, 256)
        # The half-precision model sometimes overflows and returns NaN samples.
        # A slightly different speed avoids it.
        for nudge in (0, 0.02, -0.02, 0.04, -0.04, 0.06, -0.06, 0.08):
            wav, dur = self.s.run(None, {"input_ids": np.array([[0, *ids, 0]], np.int64), "style": styles[len(ids)], "speed": np.array([speed + nudge], np.float32)})
            wav, dur = wav[0], dur[0]
            if np.isfinite(wav).all():
                break
        else:
            raise SystemExit(f"no clean speech for: {text}")
        dur = np.maximum(np.round(dur), 1)  # what the model really used
        assert dur.sum() * 600 == len(wav)
        edges = np.concatenate([[0], np.cumsum(dur)]) * FRAME
        out = []
        space = self.t.tokenize(" ")[0]
        stops = {self.t.tokenize(c)[0] for c in ",.?!;:"}
        for i, w in enumerate(words):
            mine = [k + 1 for k, o in enumerate(owner) if o == i and ids[k] != space and ids[k] not in stops]
            out.append((w, float(edges[mine[0]]), float(edges[mine[-1] + 1])))
        n = len(wav)  # 24 kHz to 48 kHz, exactly
        spec = np.fft.rfft(wav)
        up = np.fft.irfft(np.concatenate([spec, np.zeros(n - len(spec) + 1 + (n % 2 == 0) * 0)])[: n + 1], 2 * n) * 2
        return up.astype(np.float32), out


def build(voice, lines, cast, out, noise):
    rng = np.random.default_rng(7)
    at, parts, words = 0.0, [], []
    for who, pause, text in lines:
        at += pause
        wav, ws = voice.say(text, cast[who][0], cast[who][1])
        parts.append((who, int(at * RATE), wav))
        for w, s, e in ws:
            words.append({"track": who, "text": w, "s": round((at + s) * 1000), "e": round((at + e) * 1000)})
        at += len(wav) / RATE - 0.15
    total = int((at + 0.8) * RATE)
    out.mkdir(parents=True, exist_ok=True)
    for who in range(len(cast)):
        x = np.zeros(total, np.float32)
        for w, s, wav in parts:
            if w == who:
                x[s : s + len(wav)] += wav[: total - s] * cast[who][2]
        t = np.arange(total) / RATE
        hiss, hum = noise[who]
        x += rng.standard_normal(total).astype(np.float32) * 10 ** (hiss / 20)
        x += (np.sin(2 * np.pi * 60 * t) + 0.5 * np.sin(2 * np.pi * 180 * t)).astype(np.float32) * 10 ** (hum / 20)
        assert np.isfinite(x).all() and np.abs(x).max() < 0.99
        sf.write(out / f"track{who}.wav", np.clip(x, -1, 1), RATE, "PCM_16")
    (out / "truth.json").write_text(json.dumps({"words": words}, indent=0), encoding="utf8")
    print(f"{out.name}: {total / RATE:.1f} s, {len(words)} words")


v = Voice()
want = sys.argv[1:] or ["show", "talk", "noisy"]
if "show" in want:
    build(v, SHOW, [("am_michael", 1.0, 0.9), ("bf_emma", 0.95, 0.55)], ROOT / ".fixtures/show", [(-66, -80), (-50, -56)])
if "talk" in want:
    build(v, TALK, [("af_heart", 1.05, 0.8)], ROOT / ".fixtures/talk", [(-68, -90)])
if "fresh" in want:
    build(v, FRESH, [("am_puck", 1.0, 0.8), ("af_sarah", 1.05, 0.6)], ROOT / ".fixtures/fresh", [(-60, -80), (-54, -70)])
if "noisy" in want:
    build(v, TALK, [("bm_george", 1.05, 0.6)], ROOT / ".fixtures/noisy", [(-42, -50)])
