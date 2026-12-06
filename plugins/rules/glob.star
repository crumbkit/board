# SQLite's GLOB, which a rule's `paths` are written in, for main.star.

def _set(chars, start):
    """The set token that starts at `chars[start]`, just past its `[`, and
    the index after its `]`, or None when no `]` closes it. As in SQLite, a
    `^` first negates, a `]` first is a member, and `a-z` is a range unless
    the `-` comes first, follows a range or ends the set."""
    n = len(chars)
    at = start
    invert = False
    if at < n and chars[at] == "^":
        invert = True
        at += 1
    singles = []
    ranges = []
    if at < n and chars[at] == "]":
        singles.append("]")
        at += 1
    prior = None
    for k in range(at, n):
        if k < at:
            continue
        c = chars[k]
        if c == "]":
            return ["[", invert, singles, ranges], k + 1
        if c == "-" and prior != None and k + 1 < n and chars[k + 1] != "]":
            ranges.append((prior, chars[k + 1]))
            prior = None
            at = k + 2
        else:
            singles.append(c)
            prior = c
            at = k + 1
    return None, n

def tokens_of(pattern):
    """`pattern`'s tokens, or None when a `[` has no closing `]`, which
    SQLite's GLOB lets match nothing."""
    chars = [c for c in pattern.elems()]
    tokens = []
    at = 0
    for k in range(len(chars)):
        if k < at:
            continue
        c = chars[k]
        if c == "[":
            token, at = _set(chars, k + 1)
            if token == None:
                return None
            tokens.append(token)
        else:
            tokens.append(["=", c] if c not in ("*", "?") else [c])
            at = k + 1
    return tokens

def _one(token, c):
    if token[0] == "?":
        return True
    if token[0] == "=":
        return token[1] == c
    seen = c in token[2]
    for low, high in token[3]:
        if c >= low and c <= high:
            seen = True
    return seen != token[1]

def _matches(tokens, text):
    """Whether `tokens` match the whole of `text`: `after[j]` holds whether
    the tokens from the current one on match `text` from character `j`."""
    chars = [c for c in text.elems()]
    m = len(chars)
    after = [False] * m + [True]
    for i in range(len(tokens) - 1, -1, -1):
        token = tokens[i]
        here = [False] * (m + 1)
        for j in range(m, -1, -1):
            if token[0] == "*":
                here[j] = after[j] or (j < m and here[j + 1])
            elif j < m and _one(token, chars[j]):
                here[j] = after[j + 1]
        after = here
    return after[0]

def glob(pattern, text):
    """Whether SQLite's `text GLOB pattern` holds: `*` matches any run of
    characters, `/` among them, `?` one character, and `[...]` one
    character of a set."""
    tokens = tokens_of(pattern)
    return tokens != None and _matches(tokens, text)
