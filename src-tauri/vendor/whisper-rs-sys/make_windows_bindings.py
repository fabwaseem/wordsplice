"""Derives src/bindings_windows.rs from the crate's Linux src/bindings.rs.

Keeps only whisper/ggml items (their layouts have no `long`, so they match the
Windows ABI) and gives C enums the signed type MSVC uses. This lets the app
build without LLVM. The generated size asserts still run at compile time.
"""
import re
src = open("src/bindings.rs", encoding="utf-8").read().split("\n")
items, cur, depth = [], [], 0
for line in src:
    cur.append(line)
    depth += line.count("{") + line.count("(") + line.count("[") - line.count("}") - line.count(")") - line.count("]")
    s = line.strip()
    if depth == 0 and s and not (s.startswith("#[") and not s.startswith("#[allow(clippy::unnecessary_operation")) and not s.startswith("//"):
        if s.endswith(("}", ";")):
            items.append("\n".join(cur)); cur = []
items.append("\n".join(cur))
KEEP = re.compile(r"\b(whisper_\w+|ggml_\w+|gguf_\w+|WHISPER_\w+|GGML_\w+|__BindgenBitfieldUnit|FP_\w+)\b")
DROP = re.compile(r"\b(_IO_\w+|FILE|__gnuc_va_list|va_list|__va_list_tag|wchar_t|max_align_t)\b")
out = []
for it in items:
    if DROP.search(it) or not KEEP.search(it):
        continue
    it = re.sub(r"^(pub type \w+ = )::std::os::raw::c_uint;", r"\1::std::os::raw::c_int;", it, flags=re.M)
    out.append(it)
open("src/bindings_windows.rs", "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print(len(items), "->", len(out))
