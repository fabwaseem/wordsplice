# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

"""Makes labelled speech to train the small sound classifier in core/speech/sounds.bin.
   python scripts/make-sounds.py <part> <parts>   (run several parts at once)
Every clip is generated, so each 10 ms has a known sound. The voices and
sentences of the test fixtures are left out, so the tests stay fair."""
import random, sys, re
from pathlib import Path
import numpy as np, onnxruntime as ort
from kokoro_onnx.tokenizer import Tokenizer
ROOT = Path(__file__).resolve().parent.parent; K = ROOT / ".fixtures/tts/kokoro"; OUT = ROOT / ".fixtures/sounds"; OUT.mkdir(exist_ok=True)
VOICES = [v for v in sorted(p.stem for p in (K / "voices").glob("*.bin")) if v not in ("af_heart", "bm_george", "am_michael", "bf_emma")]
W = {
 "who": "the teacher|my brother|a journalist|this village|our neighbour|the old captain|her daughter|the committee|every student|George|a young chef|the museum|your doctor|the orchestra|his uncle|the shopkeeper|a farmer in Wales|the whole class|nobody|someone|the judge|Alice and Tom|the driver|a visitor|the engineer".split("|"),
 "did": "found|bought|measured|forgot|painted|carried|described|watched|borrowed|questioned|repaired|finished|chose|threw away|cleaned|opened|pushed|joined|enjoyed|hid|kept|sold|wrote about|laughed at|thought about|argued over|voted for|asked for|looked after|gave up".split("|"),
 "what": "a yellow boat|three large boxes|the kitchen window|some fresh bread|an enormous map|the final chapter|a cheap guitar|the garden fence|twenty blue chairs|a broken zipper|the evening news|this short film|a jar of honey|the wrong ticket|several fish|a pair of leather gloves|the church bell|an unusual question|a glass of orange juice|the project budget|a very quiet engine|thick wool socks|the first version|a treasure chest|the smooth stone|eight eggs|both of the vases|a strange noise|the thin rope|a measure of justice".split("|"),
 "how": "yesterday|before lunch|in the rain|without any help|for a while|on Thursday morning|at the station|with great care|just in time|under the bridge|last week|because it was cheaper|after the meeting|during the long winter|near the edge|as usual|by mistake|quite slowly|over the phone|from the beginning".split("|"),
 "join": "and|but|so|because|although|while|then|when|if|or".split("|"),
 "lead": "Well,|You know,|I think|Actually,|Of course,|Um,|Uh,|Honestly,|Yes,|No,|Okay, so|Right,|I mean,|Look,|Oh,|To be fair,|In the end,|Maybe|Perhaps|Hmm,".split("|"),
 "q": "How much does it cost?|Where did you go?|What happens next?|Is that really true?|Why would they do that?|Could you say that again?|Who was there?|Do you agree?|Which one is yours?|Are we ready?".split("|"),
 "misc": "It was only about five or six hours, not more.|There is nothing better than hot soup and good company.|She usually chooses the shorter path through the woods.|That thing over there belongs to them.|We should have told you sooner.|Zebras, foxes and hedgehogs share the poster.|The quick answer is yes, the longer answer is it depends.|I would rather be early than late.|They had to wait outside, which was fine with us.|You have to put your hand up if you want to speak.|People say the best ideas come in the shower.|He said he could, and he did.|Take the second road on the left, then go up the hill.|All of our members get the show a day early.|It is a joy to watch her work.|A decision like that affects everyone.".split("|"),
}
def sentence(r):
    k = r.random(); p = lambda n: r.choice(W[n])
    core = f"{p('who')} {p('did')} {p('what')} {p('how')}"
    if k < .15: return p("misc")
    if k < .25: return p("q")
    if k < .5: return f"{p('lead')} {core}."
    if k < .75: return f"{core}, {p('join')} {p('who')} {p('did')} {p('what')}."
    return core[0].upper() + core[1:] + "."
s = ort.SessionOptions(); s.intra_op_num_threads = 2
sess = ort.InferenceSession(str(K / "model_fp16.onnx"), s); tok = Tokenizer(); inv = {tok.tokenize(c)[0]: c for c in tok.vocab if len(c) == 1 and tok.tokenize(c)}
part, parts = int(sys.argv[1]), int(sys.argv[2]); audio, lab, name = [], [], []
for i in range(part, 360, parts):
    r = random.Random(i); v = VOICES[i % len(VOICES)]; text = sentence(r)
    ids = tok.tokenize(tok.phonemize(text, "en-us")); st = np.fromfile(K / f"voices/{v}.bin", np.float32).reshape(-1, 1, 256)
    wav, dur = sess.run(None, {"input_ids": np.array([[0, *ids, 0]], np.int64), "style": st[len(ids)], "speed": np.array([r.uniform(.85, 1.2)], np.float32)})
    if not np.isfinite(wav).all(): continue
    audio.append(wav[0]); lab.append((["^", *[inv.get(x, "?") for x in ids], "$"], dur[0])); name.append((v, text))
np.save(OUT / f"part{part}.npy", np.array([audio, lab, name], dtype=object), allow_pickle=True)
print(part, len(audio), sum(map(len, audio)) / 24000)
