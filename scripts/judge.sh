#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum

# Refines the fixtures' words again, cuts every one, and logs each judgement.
cd "$(dirname "$0")/../src-tauri" || exit 1
cargo build --example hear 2>&1 | grep -E "^error" -A9 && exit 1
exe=$(ls -t target/debug/examples/hear.exe | head -1)
for f in show/0 show/1 talk/0 noisy/0 fresh/0 fresh/1; do n=${f%/*}; k=${f#*/}
  [ -f ../.fixtures/heard/base.en-$n-track$k.json ] || RAW=1 $exe ../.fixtures/models/ggml-base.en-q5_1.bin ../.fixtures/$n/track$k.wav ../.fixtures/heard/base.en-$n-track$k.json || exit 1
  $exe refine ../.fixtures/$n/track$k.wav ../.fixtures/heard/base.en-$n-track$k.json ../.fixtures/heard/ref-$n-track$k.json || exit 1
done
SEAMS=1 cargo test --test cuts -- --nocapture > ../.fixtures/test.log 2>&1
grep -E "^error|panicked|^  |single|test result" -A1 ../.fixtures/test.log | grep -v -E "Compil|Finish|Running|^--|SEAM"
