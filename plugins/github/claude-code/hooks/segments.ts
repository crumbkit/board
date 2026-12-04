import type { Word } from './command'

// Main's reader of a Bash command's words, moved here from command.ts
// unchanged. It reads every command in a checkout no boundary covers (rule 1).

/**
 * The words of each simple command in `source`, split at `;`, `&&`, `||`,
 * `|`, `&`, parentheses and line ends. A word holding `$`, a backtick or a
 * glob is `dynamic`: its text is not what the shell will see. The bodies of
 * here-documents are skipped. `null` when a quote or `$(` is not closed.
 */
export function segments(source: string): Word[][] | null {
  /** The here-document `<<` at `i` opens: its tag, whether tabs are stripped, and the index after the tag. */
  const opened = (i: number): { tag: string; strip: boolean; end: number } | null => {
    const strip = source[i + 2] === '-'
    const found = /^\s*(['"]?)([^\s'"<>;&|()]+)\1/.exec(source.slice(i + (strip ? 3 : 2)))
    return found === null ? null : { tag: found[2] as string, strip, end: i + (strip ? 3 : 2) + found[0].length }
  }
  /** The index after the bodies of `pending`, which start at line start `i`, each ending at its tag's line. */
  const bodies = (i: number, pending: { tag: string; strip: boolean }[]): number => {
    for (const { tag, strip } of pending.splice(0)) {
      while (i < source.length) {
        const end = source.indexOf('\n', i)
        const line = source.slice(i, end < 0 ? source.length : end)
        i = end < 0 ? source.length : end + 1
        if ((strip ? line.replace(/^\t+/, '') : line) === tag) break
      }
    }
    return i
  }
  const all: Word[][] = []
  let words: Word[] = []
  let word: Word | null = null
  let skipNext = false
  const heredocs: { tag: string; strip: boolean }[] = []
  const endWord = () => {
    if (word !== null && !skipNext) words.push(word)
    else if (word !== null) skipNext = false
    word = null
  }
  const endSegment = () => {
    endWord()
    skipNext = false
    if (words.length > 0) all.push(words)
    words = []
  }
  const add = (text: string, raw: string, dynamic = false) => {
    word ??= { text: '', raw: '', dynamic: false }
    word.text += text
    word.raw += raw
    word.dynamic ||= dynamic
  }
  /** The index just past the `)` that closes the `$(` before `i`, or -1. */
  const closing = (i: number): number => {
    let depth = 1
    // A here-document's body is literal text, so a quote in it opens nothing.
    const pending: { tag: string; strip: boolean }[] = []
    for (let j = i; j < source.length; j++) {
      const c = source[j]
      if (c === '\n' && pending.length > 0) j = bodies(j + 1, pending) - 1
      else if (c === '<' && source[j + 1] === '<' && source[j + 2] !== '<') {
        const doc = opened(j)
        if (doc === null) return -1
        pending.push(doc)
        j = doc.end - 1
      } else if (c === '\\') j++
      else if (c === "'") {
        j = source.indexOf("'", j + 1)
        if (j < 0) return -1
      } else if (c === '"') {
        const end = closingQuote(j + 1)
        if (end < 0) return -1
        j = end - 1
      } else if (c === '(') depth++
      else if (c === ')' && --depth === 0) return j + 1
    }
    return -1
  }
  /** The index just past the `"` that closes the one before `i`, or -1. */
  const closingQuote = (i: number): number => {
    for (let j = i; j < source.length; j++) {
      const c = source[j]
      if (c === '\\') j++
      else if (c === '"') return j + 1
      else if (c === '$' && source[j + 1] === '(') {
        const end = closing(j + 2)
        if (end < 0) return -1
        j = end - 1
      }
    }
    return -1
  }
  let i = 0
  while (i < source.length) {
    const c = source[i] as string
    if (c === '\n') {
      endSegment()
      // The here-documents opened on that line end at their tag.
      i = bodies(i + 1, heredocs)
    } else if (c === ' ' || c === '\t') {
      endWord()
      i++
    } else if (c === '#' && word === null) {
      const end = source.indexOf('\n', i)
      i = end < 0 ? source.length : end
    } else if (';&|'.includes(c)) {
      endSegment()
      i++
    } else if (c === '(' || c === ')') {
      // A subshell's bounds are segments of their own, with no text, so `writes` can undo a `cd` inside one.
      endSegment()
      all.push([{ text: '', raw: c, dynamic: false }])
      i++
    } else if (c === '<' && source[i + 1] === '<' && source[i + 2] !== '<') {
      endWord()
      const doc = opened(i)
      if (doc === null) return null
      heredocs.push(doc)
      i = doc.end
    } else if (c === '<' || c === '>') {
      // A redirection: its operator and its target are not words of the command.
      // A file descriptor before it, such as the 2 of 2>&1, is not a word either.
      if (/^\d+$/.test((word as Word | null)?.raw ?? '')) word = null
      endWord()
      i++
      while (i < source.length && '<>&|'.includes(source[i] as string)) i++
      if (source[i - 1] === '&' && /\d|-/.test(source[i] ?? '')) i++
      else skipNext = true
    } else if (c === "'") {
      const end = source.indexOf("'", i + 1)
      if (end < 0) return null
      add(source.slice(i + 1, end), source.slice(i, end + 1))
      i = end + 1
    } else if (c === '"') {
      const end = closingQuote(i + 1)
      if (end < 0) return null
      const inner = source.slice(i + 1, end - 1)
      add(inner.replace(/\\(["\\$`])/g, '$1'), source.slice(i, end), /[$`]/.test(inner))
      i = end
    } else if (c === '\\') {
      add(source[i + 1] ?? '', source.slice(i, i + 2))
      i += 2
    } else if (c === '$' && source[i + 1] === '(') {
      const end = closing(i + 2)
      if (end < 0) return null
      add('', source.slice(i, end), true)
      i = end
    } else {
      add(c, c, '$`*?['.includes(c))
      i++
    }
  }
  endSegment()
  return all
}
