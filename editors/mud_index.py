"""A tolerant source index for incomplete MUD programs and precise LSP ranges.

Only the compiler diagnoses or infers types. This index connects its declarations
to editable name tokens (including function arguments), even during a parse error.
"""

import re
from bisect import bisect_left, bisect_right
from dataclasses import dataclass
from itertools import islice
from pathlib import Path
from urllib.parse import unquote, urlsplit

from mud_language import (
    BIN_FUNCTIONS, BIN_HELPER, BIN_OUTPUTS, BIN_READS, BIN_STATE, BIN_VOCABULARY, FFT_SIZES,
    FUNCTIONS, KEYWORDS, TEMPO_VALUES, TYPES, VOCABULARY,
)

MAX_BYTES = 1 << 20
LEX = re.compile(
    r'(?P<comment>//[^\n]*)|(?P<string>"[^"\n]*"?)|'
    r'(?P<word>[A-Za-z_][A-Za-z_0-9]*)|'
    r'(?P<number>(?:[0-9]+(?:\.(?!\.)[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?[a-zA-Z]*)|'
    r'(?P<punct>->|\.\.|\S)'
)
# SymbolKind and CompletionItemKind are different LSP enumerations.
KINDS = {
    "plugin": (2, 9), "fn": (12, 3), "process": (12, 3), "spectral": (12, 3), "param": (7, 10),
    "state": (13, 6), "buffer": (18, 6), "let": (13, 6), "arg": (13, 6),
    "observe": (13, 6), "output": (8, 5),
    "oversample": (14, 14),
}


def file_path(uri):
    """Preserve the editor URI for replies, use canonical paths only for file identity."""
    parts = urlsplit(uri)
    if parts.scheme == "file" and parts.netloc in ("", "localhost"):
        path = Path(unquote(parts.path))
        if path.is_absolute():
            try:
                return path.resolve()
            except (OSError, RuntimeError, ValueError):
                pass
    return None


@dataclass(eq=False)
class Token:
    kind: str
    text: str
    start: int
    end: int


@dataclass(eq=False)
class Symbol:
    doc: "Document"
    token: Token
    role: str
    start: int
    end: int
    parent: "Symbol" = None
    annotation: str = ""
    header: str = ""

    @property
    def name(self):
        return self.token.text

    def location(self):
        return self.doc.location(self.token)

    def visible_at(self, offset):
        # The expression in 'let real = real * 0.5;' reads the original bin.
        # The local binding shadows that input only after the assignment.
        if self.role == "arg":
            return self.token.end <= offset
        return self.end <= offset and self.doc.text[self.end - 1:self.end] == ";"

    def info(self):
        data = {"name": self.name, "kind": KINDS[self.role][0], "location": self.location()}
        if self.parent:
            data["containerName"] = self.parent.name
        return data


class Text:
    """Positions in the same string as Python offsets, MUD coordinates and UTF-16."""

    def __init__(self, text):
        self.text = text
        self.lines = [0] + [m.end() for m in re.finditer("\n", text)]
        # Each non-BMP scalar contributes one extra code unit. A sparse table
        # keeps repeated range lookups cheap even on long, minified lines.
        self.wide = [m.start() for m in re.finditer(r"[^\x00-\uffff]", text)]
        self.low_surrogates = [offset + i + 1 for i, offset in enumerate(self.wide)]

    def units(self, offset):
        return offset + bisect_left(self.wide, offset)

    def bounds(self, line):
        if line >= len(self.lines):
            return len(self.text), len(self.text)
        start = self.lines[max(0, line)]
        if line + 1 >= len(self.lines):
            return start, len(self.text)
        end = self.lines[line + 1] - 1
        return start, end - int(end > start and self.text[end - 1] == "\r")

    def position(self, offset):
        offset = min(max(0, offset), len(self.text))
        line = bisect_right(self.lines, offset) - 1
        return {"line": line, "character": self.units(offset) - self.units(self.lines[line])}

    def offset(self, pos):
        line, char = pos["line"], pos["character"]
        if not isinstance(line, int) or not isinstance(char, int) or min(line, char) < 0:
            raise ValueError("Invalid document position")
        start, end = self.bounds(line)
        absolute = min(self.units(start) + char, self.units(end))
        return absolute - bisect_right(self.low_surrogates, absolute)

    def compiler_offset(self, span):
        # MUD columns count Unicode scalars, LSP counts UTF-16 code units.
        start, end = self.bounds(max(0, int(span.get("line", 1)) - 1))
        return min(end, start + max(0, int(span.get("column", 1)) - 1))

    def span(self, start, end):
        return {"start": self.position(start), "end": self.position(end)}


def read_source(path, limit=MAX_BYTES):
    """Bound all file reads, including files growing during a workspace refresh."""
    try:
        if path.is_file() and path.stat().st_size <= limit:
            with path.open("rb") as stream:
                data = stream.read(limit + 1)
            if len(data) <= limit:
                return data.decode("utf-8")
    except (OSError, ValueError):
        pass
    return None


class Document(Text):
    def __init__(self, uri, text, version=None):
        super().__init__(text)
        self.uri, self.version = uri, version
        self.path = file_path(uri)
        self.size = len(text.encode("utf-8"))
        # Match the compiler's limits on bytes and tokens during recovery.
        self.tokens = []
        if self.size <= MAX_BYTES:
            self.tokens = [Token(m.lastgroup, m.group(), m.start(), m.end())
                           for m in islice(LEX.finditer(text), 65536)]
        self.starts = [t.start for t in self.tokens]
        self.names = [t for t in self.tokens if t.kind == "word"]
        self.fragment = bool(self.names and self.names[0].text in (
            "state", "param", "fn", "process", "spectral", "oversample", "buffer", "analysis", "view", "tail", "include", "script"))
        self.links = {}
        self.calls = set()
        self.symbols = {}
        self.scopes = []
        self._scan([t for t in self.tokens if t.kind != "comment"])
        self.scope_starts = [scope.start for scope in self.scopes]

    def location(self, token):
        return {"uri": self.uri, "range": self.span(token.start, token.end)}

    def token_at(self, offset, touch_word=False):
        i = bisect_right(self.starts, offset) - 1
        if i < 0:
            return None
        token = self.tokens[i]
        if touch_word and token.kind != "word" and token.start == offset and i:
            token = self.tokens[i - 1]
        if offset < token.end or (touch_word and token.kind == "word" and offset == token.end):
            return token
        return None

    def scope_at(self, offset):
        index = bisect_right(self.scope_starts, offset) - 1
        if index >= 0:
            scope = self.scopes[index]
            if offset < scope.end:
                return scope
            if offset == scope.end == len(self.text) and not self.text.endswith("}"):
                return scope
        return None

    def _scan(self, tokens):
        """Index declaration names and block extents without requiring valid expressions."""
        blocks, stack, boundaries = {}, [], {}
        boundary = len(self.text)
        for t in reversed(tokens):
            if t.text == "}":
                stack.append(t.end)
            if t.text == "{":
                blocks[t] = stack.pop() if stack else len(self.text)
            if t.text in (";", "{", "}"):
                boundary = t.end
            boundaries[t] = boundary

        plugin = scope = None
        body_start = 0
        for i, word in enumerate(tokens):
            if scope and word.start >= scope.end:
                scope = None
            if word.kind != "word":
                continue
            following = tokens[i + 1] if i + 1 < len(tokens) else None
            if following and following.text == "(":
                self.calls.add(word)
            if word.text in ("include", "view", "script") and following and following.kind == "string":
                semi = tokens[i + 2] if i + 2 < len(tokens) else None
                end = semi.end if semi and semi.text == ";" else None
                self.links[following] = (word.text, word.start, end)
                continue

            role = word.text
            named = role in ("plugin", "fn", "state", "param", "buffer", "let", "observe")
            if role == "spectral" and following and following.kind == "word" and i + 2 < len(tokens):
                after = tokens[i + 2]
                named = (after.kind == "number" or
                         (after.kind == "word" and after.text not in ("spread", "overlap", "offline")))
            if named and (not following or following.kind != "word"):
                continue
            if scope and scope.role == "fn" and word.start < body_start and following and following.text == ":":
                role, named = "arg", False
            elif role in ("spectral", "oversample") and (scope or word in self.symbols):
                continue
            elif scope and scope.role == "spectral" and role in BIN_OUTPUTS and following and following.text == "=":
                role = "output"
            elif role == "output" and (not following or following.text != "="):
                continue
            elif not named and role not in ("output", "process", "spectral", "oversample"):
                continue

            name = following if named else word
            owner = scope if scope and role in ("arg", "let", "observe", "output", "state") else plugin
            item = Symbol(self, name, role, word.start, boundaries[word], owner)
            self.symbols[name] = item
            if role == "oversample":
                item.header = "oversample"
                if following and following.kind in ("number", "word"):
                    item.header += " " + following.text
                    if i + 3 < len(tokens) and tokens[i + 2].text == "offline":
                        item.header += " offline " + tokens[i + 3].text
            elif role in ("fn", "plugin", "process", "spectral"):
                brace = next((t for t in tokens[i + 1:i + 256]
                              if t.text in ("{", ";", "}")), None)
                if brace in blocks:
                    item.end = blocks[brace]
                if role == "plugin":
                    plugin = item
                else:
                    scope = item
                    self.scopes.append(item)
                    body_start = brace.start if brace else len(self.text)
                    if role in ("fn", "spectral"):
                        end = min(body_start, word.start + 512)
                        item.header = " ".join(self.text[word.start:end].split())
            else:
                j = i + (2 if named else 1)
                if role == "param" and j < len(tokens) and tokens[j].kind == "string":
                    j += 1
                if j + 1 < len(tokens) and tokens[j].text == ":":
                    item.annotation = tokens[j + 1].text
                    if role == "arg":
                        item.end = tokens[j + 1].end


class Project:
    """One plugin and its transitive includes. Never search unrelated workspaces."""

    def __init__(self, root, opened):
        self.root = root
        self.docs = {root.uri: root}
        self.by_path = {root.path: root} if root.path else {}
        self.links = {}
        self.paths = set(self.by_path)
        self.overlay = None
        self.metadata = {}
        self.params = {}
        if root.path:
            self._follow(root, opened, 1)
        self.globals = {}
        self.locals = {}
        self.latency_samples = 0
        self.fft_size = 0
        self.stages = {}
        self.factor = 1
        self.spectral = any(scope.role == "spectral" and scope.name == "spectral" for doc in self.docs.values() for scope in doc.scopes)
        self.process = any(scope.role == "process" for doc in self.docs.values() for scope in doc.scopes)
        self.oversample = None
        self.has_tail = any(t.text == "tail" for doc in self.docs.values() for t in doc.names)
        for doc in self.docs.values():
            for item in doc.symbols.values():
                if item.role == "state" and item.parent and item.parent.role in ("fn","spectral"):
                    self.locals.setdefault(item.parent, {})[item.name] = item
                elif item.role in ("param", "state", "fn", "buffer") or (item.role == "spectral" and item.name != "spectral"):
                    self.globals[item.name] = item
                elif item.role == "oversample":
                    self.oversample = item
                elif item.role in ("arg", "let", "observe", "output") and item.parent:
                    if item.role != "observe" or item.parent.role == "process":
                        self.locals.setdefault(item.parent, {})[item.name] = item

    def _follow(self, doc, opened, depth):
        for token, (kind, _, _) in doc.links.items():
            if not token.text.endswith('"') or len(token.text) < 3:
                continue
            name = Path(token.text[1:-1])
            if name.is_absolute() or depth > 16 or len(self.paths) >= 64:
                continue
            try:
                path = (doc.path.parent / name).resolve()
                path.relative_to(self.root.path.parent)
                self.paths.add(path)
                self.links[token] = path
                if kind in ("view", "script") or path in self.by_path:
                    continue
                remaining = MAX_BYTES - sum(d.size for d in self.docs.values())
                child = opened.get(path)
                if not child:
                    text = read_source(path, remaining)
                    if text is None:
                        continue
                    child = Document(path.as_uri(), text)
                if child.size > remaining:
                    continue
                self.docs[child.uri] = self.by_path[path] = child
                self._follow(child, opened, depth + 1)
            except (OSError, RuntimeError, ValueError):
                # The compiler reports missing, cyclic or out-of-bounds includes.
                continue

    @classmethod
    def discover(cls, doc, opened, folders):
        """Find an enclosing plugin for a fragment opened before its entry point.

        Look only at nearby .mud files, inside an explicit workspace. The first
        match in the closest directory wins. Never crawl a directory tree.
        """
        if not doc.path or not doc.fragment:
            return None
        parents = list(doc.path.parents)
        boundary = next((i for i, p in enumerate(parents) if p in folders), None)
        if boundary is None:
            return None
        remaining, budget = 64, 4 * MAX_BYTES
        for folder in parents[:min(boundary + 1, 8)]:
            try:
                entries = sorted(p for p in islice(folder.iterdir(), 1024) if p.suffix == ".mud")
            except OSError:
                continue
            for path in entries:
                if path in opened or path.is_symlink():
                    continue
                if not remaining or budget <= 0:
                    return None
                remaining -= 1
                text = read_source(path, min(budget, MAX_BYTES))
                if not text:
                    continue
                budget -= len(text.encode("utf-8"))
                if "include" not in text or "plugin" not in text:
                    continue
                root = Document(path.as_uri(), text)
                if root.names and root.names[0].text == "plugin":
                    project = cls(root, opened)
                    if doc.uri in project.docs:
                        return project
        return None

    def inspect_params(self):
        if not self.root.path or not self.root.links:
            return {"source": self.root.text}
        source = self.root.text
        for doc in self.docs.values():
            if doc is self.root or doc.version is None:
                continue
            if read_source(doc.path, doc.size) == doc.text:
                continue
            self.overlay = Overlay(self)
            source = self.overlay.text
            break
        return {"path": str(self.root.path), "source": source}

    def affected(self, paths):
        if self.paths.intersection(paths):
            return True
        # Imports are compiler-resolved. Refresh on saved dependencies inside
        # the entry view directory, including newly created missing modules.
        return any(p and p.suffix in (".mudx", ".css", ".metal", ".wgsl")
                   and any(v.suffix == ".mudx" and v.parent in p.parents for v in self.paths)
                   for p in paths)

    def locate(self, span):
        doc = self.root
        path = span.get("file")
        if self.root.path and path and not path.startswith("<"):
            try:
                doc = self.by_path.get((self.root.path.parent / path).resolve(), doc)
            except (OSError, RuntimeError, ValueError):
                pass
        if doc is self.root and self.overlay:
            return self.overlay.locate(span)
        return doc, doc.compiler_offset(span)

    def inspect(self, result):
        self.latency_samples = result.get("latency_samples", 0)
        self.stages = {s["name"]: s for s in result.get("spectral_stages", [])}
        self.factor = result.get("oversample", 1)
        self.fft_size = result.get("fft_size", self.latency_samples if self.spectral else 0)
        self.params = {p["id"]: p for p in result.get("params", [])}
        for row in result.get("symbols", []):
            doc, offset = self.locate(row)
            token = doc.token_at(offset)
            item = doc.symbols.get(token)
            if item and item.name == row.get("name"):
                self.metadata[item] = row

    def diagnostic(self, error):
        doc, start = self.locate(error)
        file = error.get("file")
        if file and self.root.path and Path(file).suffix in (".mudx", ".css", ".metal", ".wgsl"):
            try:
                path = (self.root.path.parent / file).resolve()
                path.relative_to(self.root.path.parent)
                text = read_source(path, MAX_BYTES)
                if text is not None:
                    doc = Document(path.as_uri(), text)
                    start = doc.compiler_offset(error)
            except (OSError, RuntimeError, ValueError):
                pass
        token = doc.token_at(start)
        end = token.end if token else min(start + 1, doc.bounds(doc.position(start)["line"])[1])
        return doc.uri, {
            "range": doc.span(start, end), "severity": 1, "source": "mud",
            "code": error.get("code", "MUD"), "message": error["message"]
        }

    def resolve(self, doc, token):
        if token in doc.symbols:
            return doc.symbols[token]
        name = token.text
        global_item = self.globals.get(name)
        if token in doc.calls:
            # A control named 'gain' and the builtin call gain(...) can coexist.
            return global_item if global_item and global_item.role in ("fn", "spectral") else None
        scope = doc.scope_at(token.start)
        local = self.locals.get(scope, {}).get(name)
        if local and local.visible_at(token.start):
            return local
        if scope and scope.role == "fn":
            return None
        return global_item

    def definition(self, doc, token):
        if token in self.links:
            path = self.links[token]
            if path in self.by_path:
                return {"uri": self.by_path[path].uri, "range": self.by_path[path].span(0, 0)}
            if path.is_file():
                return {"uri": path.as_uri(), "range": doc.span(0, 0)}
        if token and token.kind == "word":
            item = self.resolve(doc, token)
            if item:
                return item.location()
        return None

    def references(self, doc, token, include_declaration):
        if not token or token.kind != "word":
            return []
        target = self.resolve(doc, token)
        if not target and not self.builtin(doc, token):
            return []
        return [
            source.location(t)
            for source in self.docs.values() for t in source.names
            if t.text == token.text and self.resolve(source, t) is target
            and (target or self.builtin(source, t))
            and (include_declaration or not target or t is not target.token)
        ]

    def builtin(self, doc, token):
        # A global named beat in an older plugin still wins. A pure helper
        # cannot capture that control or see the hidden host value.
        if token.text in TEMPO_VALUES and (token.text in self.globals or token in doc.calls):
            return None
        if token.text == "state" and self.spectral:
            return 14, "state", BIN_STATE
        if token.text == "fn" and self.spectral:
            return 14, "fn", BIN_HELPER
        if token.text in BIN_VOCABULARY:
            scope = doc.scope_at(token.start)
            if scope and scope.role == "spectral":
                return BIN_VOCABULARY[token.text]
            if scope and scope.role == "fn":
                return BIN_READS.get(token.text) if self.spectral else None
        return VOCABULARY.get(token.text)

    def semantic_tokens(self, doc):
        """Highlight immutable reads even when a helper lives in a separate include."""
        data = []
        line = column = 0
        for token in doc.names:
            if token.text in TEMPO_VALUES:
                if token.text in self.globals:
                    continue
            elif token.text not in BIN_READS or not (self.spectral or getattr(doc.scope_at(token.start), "role", None) == "spectral"):
                continue
            if self.resolve(doc, token):
                continue
            scope = doc.scope_at(token.start)
            function = token.text in BIN_FUNCTIONS
            if not scope or function != (token in doc.calls):
                continue
            pos = doc.position(token.start)
            row, start = pos["line"], pos["character"]
            # Relative UTF-16 positions. MUD identifiers are ASCII. Both kinds
            # use defaultLibrary (bit 1) and variables also use readonly (bit 0).
            data.extend((row - line, start - column if line == row else start,
                         len(token.text), int(function), 2 if function else 3))
            line, column = row, start
        return {"data": data}

    def describe(self, item):
        row = self.metadata.get(item, {})
        ty = row.get("type") or item.annotation
        label = item.name if item.role in ("arg", "process", "spectral", "output") else f"{item.role} {item.name}"
        if item.role == "output" and item.name in BIN_OUTPUTS:
            ty = "Float"
        detail = item.header or (f"{label}: {ty}" if ty else label)
        notes = []
        if item.role == "param" and item.name in self.params:
            p = self.params[item.name]
            if p.get("label"):
                notes.append(f'Host name: "{p["label"]}". Use {p["id"]} for automation and state.')
            unit = "" if p["unit"] == "Float" else p["unit"]
            detail += f" = {p['default']:g}{unit} in {p['min']:g}{unit}..{p['max']:g}{unit}"
            if p.get("smooth_ms"):
                detail += f" smooth {p['smooth_ms']:g}ms"
        if row.get("deps"):
            notes.append("Depends on " + ", ".join(row["deps"]) + ".")
        if item.role == "state" and (self.spectral or getattr(item.parent, "role", None) == "spectral"):
            notes.append(BIN_STATE)
        elif item.role == "fn" and self.spectral:
            notes.append(BIN_HELPER)
        elif item.role == "output" and item.name in BIN_OUTPUTS:
            notes.append(BIN_OUTPUTS[item.name])
        elif item.role == "observe":
            notes.append(f"Read this local later in process. Render it separately with --tap {item.name}.")
        elif item.role in KEYWORDS:
            notes.append(KEYWORDS[item.role])
        if item.role in ("plugin", "process") and self.oversample:
            notes.append(self.oversample.header + " sets the internal sample rate.")
        if item.role == "spectral" and item.name != "spectral":
            notes.append("One signal in, one signal out. Use " + item.name + "(input) or input |> " + item.name + ".")
            if "latency_samples" in row:
                notes.append(f"{row['latency_samples']} host samples of latency.")
        elif self.spectral and item.role in ("plugin", "spectral") and self.latency_samples:
            stage = self.stages.get("spectral", {})
            n = stage.get("fft_size", self.fft_size)
            hop = stage.get("hop_samples", n // 4)
            notes.append(f"{n * self.factor // 2 + 1} bins per channel, {hop} samples per hop, "
                         f"{self.latency_samples} samples of latency.")
            if stage.get("spread"):
                notes.append(f"Spread processing adds {8 * max(1, n // 256)} samples to distribute each hop.")
        elif item.role in ("plugin", "process", "oversample") and self.latency_samples:
            notes.append(f"{self.latency_samples} samples of latency.")
        return detail, " ".join(notes)

    def hover(self, doc, token, markdown):
        if not token or token.kind != "word":
            return None
        item = self.resolve(doc, token)
        if item:
            detail, notes = self.describe(item)
        else:
            entry = self.builtin(doc, token)
            if not entry:
                return None
            _, detail, notes = entry
        if markdown:
            detail = "~~~mud\n" + detail + "\n~~~"
        contents = {"kind": "markdown" if markdown else "plaintext",
                    "value": (detail + "\n\n" + notes).rstrip()}
        return {"contents": contents, "range": doc.span(token.start, token.end)}

    @staticmethod
    def statement_start(doc, offset):
        """A partial identifier may already be under the cursor."""
        index = bisect_left(doc.starts, offset) - 1
        if index >= 0 and doc.tokens[index].kind == "word" and doc.tokens[index].end >= offset:
            index -= 1
        while index >= 0 and doc.tokens[index].kind == "comment":
            index -= 1
        return index < 0 or doc.tokens[index].text in ("{", ";", "}")

    def available_outputs(self, doc, scope, offset):
        """Spectral outputs are assignment targets, never readable expressions."""
        if not self.statement_start(doc, offset):
            return set()
        assigned = {item.name for item in self.locals.get(scope, {}).values()
                    if item.role == "output" and not item.token.start <= offset <= item.token.end}
        if "mask" in assigned:
            return set()
        if assigned:
            return {"realOut", "imagOut"} - assigned
        return set(BIN_OUTPUTS)

    def process_snippets(self, doc, offset):
        if self.spectral or self.process or not self.statement_start(doc, offset):
            return
        if not self.oversample:
            if "quality" not in self.globals and not any(s.role == "buffer" for s in self.globals.values()):
                yield {"label": "qualityDrive", "kind": 15, "insertTextFormat": 2,
                       "detail": "Saturator with a quality menu",
                       "insertText": "param quality \"Quality\": Choice = High { Eco=1, Normal=2, High=4, Ultra=8 };\n"
                                     "oversample quality;\nprocess {\n\toutput = 0.5 * tanh(input * ${1:6});\n}$0"}
            yield {"label": "oversampledDrive", "kind": 15, "insertTextFormat": 2,
                   "detail": "Oversampled soft clipping",
                   "documentation": "Pick a factor and drive amount for a nonlinear process block.",
                   "insertText": "oversample ${1|2,4,8,16,32|};\nprocess {\n\toutput = tanh(input * ${2:2});\n}$0"}
        if "beat" not in self.globals:
            # Keep the declaration and both uses linked while editing the name.
            def fresh(name):
                candidate = name
                n = 1
                while candidate in self.globals:
                    n += 1
                    candidate = f"{name}{n}"
                return candidate

            tail = "" if self.has_tail else "tail 2s;\n"
            yield {"label": "beatDelay", "kind": 15, "insertTextFormat": 2,
                   "detail": "One quarter-note delay",
                   "documentation": "Blend in a single echo, capped at two seconds. At 120 BPM the echo is 500ms late.",
                   "insertText": f"buffer ${{1:{fresh('delayLine')}}} = 2s;\n" + tail + "process {\n"
                                 f"\tlet ${{2:{fresh('echo')}}} = read($1, min(beat, 2s));\n"
                                 "\twrite($1, input);\n\toutput = lerp(input, $2, ${3:0.35});\n}$0"}

    def complete(self, doc, offset, snippets=False):
        previous = doc.token_at(offset - 1)
        if previous and (previous.kind == "comment" or
                         (previous.kind == "string" and not
                          (offset == previous.end and previous.text.endswith('"') and len(previous.text) > 1))):
            return []
        prefix = doc.text[max(0, offset - 256):offset]
        types_only = re.search(r"(?::|->)\s*[A-Za-z_]*$", prefix)
        param_type = re.search(r'\bparam\s+\w+(?:\s+"[^"]*")?\s*:\s*\w*$', prefix)
        buffer_only = re.search(r"\b(?:read|write)\s*\(\s*\w*$", prefix)
        scope = doc.scope_at(offset)
        # Insertion immediately before a block belongs to plugin scope. This
        # lets a user add oversample at the start of an existing process line.
        if scope and (offset == scope.start or
                      (scope.role in ("spectral", "process") and offset <= scope.token.end)):
            scope = None
        pure = scope and scope.role == "fn"
        spectral = scope and scope.role == "spectral"
        suffix = doc.text[offset:offset + 256]
        if not scope and re.search(r"\boversample\s+[0-9]*$", prefix):
            ending = "" if re.match(r"\d*\s*;", suffix) else ";"
            return [{"label": str(n), "kind": 12, "insertText": str(n) + ending,
                     "detail": f"Run process at {n}× the host rate"} for n in (1, 2, 4, 8, 16, 32)]
        if spectral and re.search(r"\boverlap\s+\w*$", prefix):
            return [{"label": str(n), "kind": 12, "detail": f"Advance by N/{n} host samples"}
                    for n in (4, 8, 16)]
        if spectral and re.search(r"\boffline\s+\w*$", prefix):
            return [{"label": name, "kind": 7, "detail": "Offline quality menu"}
                    for name, param in self.globals.items() if param.annotation == "Choice"]
        if spectral and re.search(r"\bspectral\s+(?:[a-zA-Z_]\w*\s+)?[0-9]*$", prefix):
            return [{"label": str(n), "kind": 12, "sortText": f"{n:04}",
                     "detail": f"{n // 2 + 1} bins, {n // 4} samples per hop, {n} samples of latency"}
                    for n in FFT_SIZES]
        if spectral and (sized := re.search(r"\bspectral\s+(?:[a-zA-Z_]\w*\s+)?(\d{3,4})\s+([A-Za-z_]*)$", prefix)):
            n = int(sized.group(1))
            if n in FFT_SIZES and "spread".startswith(sized.group(2)):
                extra = 8 * max(1, n // 256)
                picks = [{"label": "spread", "kind": 14,
                          "detail": f"Distribute the hop over {extra} samples, total latency {n + extra} samples"}]
                if not sized.group(2) and not suffix.startswith("spread"):
                    picks.append({"label": "overlap", "kind": 14, "detail": "Set 4, 8, 16 or a Choice menu"})
                return picks
            return []
        helper = pure and self.spectral
        vocabulary = VOCABULARY
        if spectral or helper:
            vocabulary = vocabulary | (BIN_READS if helper else BIN_VOCABULARY)
        functions = FUNCTIONS | BIN_FUNCTIONS if spectral or helper else FUNCTIONS
        outputs = self.available_outputs(doc, scope, offset) if spectral else set()
        items, aliases = {}, []
        if param_type:
            items["Choice"] = {"label": "Choice", "kind": 13, "detail": "Named numeric options",
                               "documentation": "Choice = High { Eco=1, High=4 }"}
        for name, (kind, detail, notes) in vocabulary.items():
            if buffer_only or (types_only and name not in TYPES) or (param_type and name == "Bool"):
                continue
            if (scope and name in KEYWORDS and name not in ("let", "return", "observe", "output")
                    and not (spectral and scope.name != "spectral" and name == "state")):
                continue
            if scope and not pure and name == "return":
                continue
            if (spectral or (not scope and self.spectral)) and name in (
                    "input", "other", "observe", "output", "process", "buffer", "read", "write", "phasor"):
                continue
            if name == "oversample" and self.oversample:
                item = self.oversample
                if item.doc is not doc or not item.token.start <= offset <= item.token.end:
                    continue
            if name == "spectral" and self.process:
                continue
            if name in TEMPO_VALUES and (not scope or name in self.globals):
                continue
            if name in BIN_OUTPUTS and name not in outputs:
                continue
            if name == "state" and (spectral or self.spectral):
                notes = BIN_STATE
            if name == "fn" and self.spectral:
                notes = BIN_HELPER
            if pure:
                if name in ("read", "write", "phasor"):
                    continue
                if name not in TYPES and name not in functions and not (helper and name in BIN_READS):
                    if name not in TEMPO_VALUES and name not in ("pi", "tau", "samplerate", "true", "false", "return", "let"):
                        continue
            items[name] = {"label": name, "kind": kind, "detail": detail, "documentation": notes}
        if not types_only:
            visible = [s for s in self.globals.values() if not pure or (s.role in ("fn", "spectral") and s is not scope)]
            visible.extend(s for s in self.locals.get(scope, {}).values() if s.visible_at(offset))
            for item in visible:
                if spectral and (item.role in ("output", "buffer", "spectral") or
                                 (scope.name != "spectral" and item.role == "state" and item.parent is not scope)):
                    continue
                if buffer_only and item.role != "buffer":
                    continue
                detail, notes = self.describe(item)
                suggestion = {"label": item.name, "kind": KINDS[item.role][1],
                              "detail": detail, "documentation": notes, "sortText": "0" + item.name}
                if item.name in functions and item.role != "fn":
                    aliases.append(suggestion)
                else:
                    items[item.name] = suggestion
        # Only suggest parentheses when they will not duplicate the user's call.
        if snippets and not re.match(r"\w*\s*\(", suffix):
            if not scope and not types_only and not buffer_only:
                aliases.extend(self.process_snippets(doc, offset))
            for name, suggestion in items.items():
                if name == "oversample" and suggestion["kind"] == 14 and not re.match(r"\w*\s*[\d;]", suffix):
                    suggestion.update(insertText="oversample ${1|2,4,8,16,32|};$0", insertTextFormat=2)
                if name == "spectral" and suggestion["kind"] == 14 and not re.match(r"\w*\s*[\d{]", suffix):
                    choices = ",".join(str(n) for n in FFT_SIZES if n != 2048)
                    snippet = "spectral ${1|2048," + choices + "|} {\n\tmask = ${2:1};\n}$0"
                    suggestion.update(insertText=snippet, insertTextFormat=2)
                if name in outputs and not re.match(r"\w*\s*=", suffix):
                    default = {"mask": "1", "realOut": "real", "imagOut": "imag"}
                    snippet = f"{name} = ${{1:{default[name]}}};"
                    if name != "mask" and len(outputs) == 3:
                        other = "imagOut" if name == "realOut" else "realOut"
                        snippet += f"\n{other} = ${{2:{default[other]}}};"
                    suggestion.update(insertText=snippet + "$0", insertTextFormat=2)
                if suggestion["kind"] != 3:
                    continue
                if name in functions:
                    args = functions[name][0].split("(", 1)[1].split(")", 1)[0]
                    names = [part.split(":")[0].strip() for part in args.split(",")]
                else:
                    arguments = self.locals.get(self.globals[name], {})
                    names = [s.name for s in arguments.values() if s.role == "arg"]
                    if self.globals[name].role == "spectral":
                        names = ["signal"]
                if re.search(r"\|>\s*\w*$", prefix):
                    names = names[1:]
                    if not names:
                        continue
                placeholders = ", ".join(f"${{{i}:{arg}}}" for i, arg in enumerate(names, 1))
                suggestion.update(insertText=f"{name}({placeholders})$0", insertTextFormat=2)
        return aliases + list(items.values())

    def document_symbols(self, doc, hierarchy):
        if not hierarchy:
            return [s.info() for s in doc.symbols.values()]
        result, nodes = [], {}
        for s in doc.symbols.values():
            node = {"name": s.name, "detail": self.describe(s)[0], "kind": KINDS[s.role][0],
                    "range": doc.span(s.start, s.end), "selectionRange": s.location()["range"]}
            nodes[s] = node
            if s.parent in nodes:
                nodes[s.parent].setdefault("children", []).append(node)
            else:
                result.append(node)
        return result


class Overlay(Text):
    """Map open fragments into the single unsaved root accepted by mud serve.

    Source pieces keep their original offsets. Injected newlines delimit comments
    and tokens even if a declaration fragment has no terminating newline.
    """

    def __init__(self, project):
        parts, visited = [], set()
        self.starts, self.origins = [], []
        length = 0

        def append(doc, start, text):
            nonlocal length
            if text:
                self.starts.append(length)
                self.origins.append((doc, start))
                parts.append(text)
                length += len(text)

        def expand(doc):
            visited.add(doc)
            cursor = 0
            for token, (kind, start, end) in doc.links.items():
                path = project.links.get(token)
                if not path or end is None:
                    continue
                child = project.by_path.get(path)
                if kind == "include" and child and child not in visited:
                    append(doc, cursor, doc.text[cursor:start])
                    append(doc, start, "\n")
                    expand(child)
                    append(child, len(child.text), "\n")
                    cursor = end
                elif doc is not project.root:
                    # Nested view paths and unresolved includes are relative to their owner.
                    relative = path.relative_to(project.root.path.parent)
                    append(doc, cursor, doc.text[cursor:token.start])
                    append(doc, token.start, f'"{relative}"')
                    cursor = token.end
            append(doc, cursor, doc.text[cursor:])

        expand(project.root)
        super().__init__("".join(parts))

    def locate(self, span):
        offset = self.compiler_offset(span)
        i = bisect_right(self.starts, offset) - 1
        doc, original = self.origins[i]
        return doc, min(len(doc.text), original + offset - self.starts[i])
