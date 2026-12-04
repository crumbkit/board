import type { Word } from './command'

// The shell reader of rule 4, which only the covered path uses (named.ts).
// In a checkout a boundary covers, a Bash command that holds a gh word passes
// only when it is one simple command, or a chain of simple commands joined by
// `&&`, `;`, `|` or line ends, and every word in it is plain, single-quoted or
// double-quoted. A pipe does not change the words a command gets. This
// reader understands nothing else: `||`, `&`, `|&`, a subshell, `$(`, a backtick, `$'` or `$"` quoting, a here-document, process
// substitution, arithmetic, `&>`, `<>` and `>|` make it return null, and so
// does a shell keyword at the start of a command. It marks, without failing,
// what a command that runs gh may not hold but another command may: an
// expansion (`$` anywhere, a leading `~` or `=`, a glob character), a brace,
// and a redirection. Main's segments() in command.ts stays the reader of an
// uncovered checkout (rule 1).

/** A word as the reader sees it: `dynamic` when the shell expands it, `braced` when it holds an unquoted brace. */
export type Token = Word & { braced: boolean }

/**
 * One simple command: its words, apart from redirections, whether it
 * redirects, and whether it is part of a pipeline, where it runs in a
 * subshell. `redirects` holds each redirection as its file descriptor,
 * operator and target with no space, such as `2>/dev/null`, and `last` says
 * whether they all come after the command's last word.
 */
export type Simple = { words: Token[]; redirected: boolean; piped: boolean; redirects: string[]; last: boolean }

/** Words that start a compound command or change how the rest runs, in bash or zsh. */
const KEYWORDS = new Set([
  'if', 'then', 'else', 'elif', 'fi', 'do', 'done', 'case', 'esac', 'while', 'until', 'for', 'select', 'function',
  'time', 'coproc', 'repeat', 'foreach', 'end', 'nocorrect', 'noglob', '!', '{', '}', '[[', ']]',
])

/** A parameter reference after `$`: a name, a digit, a special parameter, or `{name}`. */
const PARAMETER = /^(?:[A-Za-z_][A-Za-z0-9_]*|[0-9@*#?$!-]|\{[A-Za-z_][A-Za-z0-9_]*\})/

/** The simple commands of `source`, in order, or null when it is anything other than a plain chain of them. */
export function chain(source: string): Simple[] | null {
  const all: Simple[] = []
  let words: Token[] = []
  let redirected = false
  // Whether the command being read follows a `|`, and whether a `|` or `&&` waits for its next command, which may follow a line end.
  let piped = false
  let open = false
  let word: Token | null = null
  // The word after a redirection operator is its target, not a word of the command.
  let target = false
  let redirects: string[] = []
  let operator = ''
  let inside = false
  const endWord = () => {
    if (word !== null && target) {
      target = false
      redirects.push(operator + word.raw)
    } else if (word !== null) {
      words.push(word)
      inside ||= redirects.length > 0
    }
    word = null
  }
  const endCommand = (pipe = false): boolean => {
    endWord()
    if (target) return false
    if (words.length > 0 || redirected) all.push({ words, redirected, piped: piped || pipe, redirects, last: !inside })
    else if (pipe || piped) return false
    words = []
    redirected = false
    redirects = []
    inside = false
    piped = pipe
    return true
  }
  /** Ends the command at a `|` or `&&`, which waits for the next one. */
  const join = (pipe: boolean): boolean => {
    if (word === null && words.length === 0 && !redirected) return false
    if (!endCommand(pipe)) return false
    open = true
    return true
  }
  const add = (text: string, raw: string, dynamic = false, braced = false) => {
    open = false
    word ??= { text: '', raw: '', dynamic: false, braced: false }
    word.text += text
    word.raw += raw
    word.dynamic ||= dynamic
    word.braced ||= braced
  }
  /** The length of the parameter reference after the `$` at `i`, or 0 when it is not one this reader accepts. */
  const parameter = (i: number): number => PARAMETER.exec(source.slice(i + 1))?.[0].length ?? 0
  let i = 0
  while (i < source.length) {
    const c = source[i] as string
    const next = source[i + 1]
    if (c === '\\' && next === '\n') i += 2
    else if (c === '\\') {
      if (next === undefined) return null
      add(next, c + next)
      i += 2
    } else if (c === ' ' || c === '\t') {
      endWord()
      i++
    } else if (c === '\n' || c === ';') {
      if (c === ';' && (next === ';' || next === '&')) return null
      if (c === '\n' && open && word === null && words.length === 0) {
        i++
        continue
      }
      if (open && word === null && words.length === 0) return null
      if (!endCommand()) return null
      i++
    } else if (c === '&') {
      if (next !== '&' || !join(false)) return null
      i += 2
    } else if (c === '#' && word === null) {
      const end = source.indexOf('\n', i)
      i = end < 0 ? source.length : end
    } else if (c === "'") {
      const end = source.indexOf("'", i + 1)
      if (end < 0) return null
      add(source.slice(i + 1, end), source.slice(i, end + 1))
      i = end + 1
    } else if (c === '"') {
      const end = quoted(i + 1)
      if (end === null) return null
      add(end.text, source.slice(i, end.at), end.dynamic)
      i = end.at
    } else if (c === '$') {
      const length = parameter(i)
      if (length === 0 && next !== undefined && !' \t\n;&'.includes(next)) return null
      add(source.slice(i, i + 1 + length), source.slice(i, i + 1 + length), true)
      i += 1 + length
    } else if (c === '<' || c === '>') {
      // A file descriptor before it, such as the 2 of 2>/dev/null, is not a word.
      const fd = word !== null && /^\d+$/.test(word.raw) ? word.raw : ''
      if (fd !== '') word = null
      endWord()
      if (next === '<' || next === '(' || next === '|' || (c === '<' && next === '>')) return null
      const start = i
      i += next === '>' && c === '>' ? 2 : 1
      redirected = true
      operator = fd + source.slice(start, i)
      if (source[i] === '&' && /[0-9-]/.test(source[i + 1] ?? '')) {
        redirects.push(operator + source.slice(i, i + 2))
        i += 2
      } else if (source[i] === '&') return null
      else target = true
    } else if (c === '|') {
      if (next === '|' || next === '&' || !join(true)) return null
      i++
    } else if ('()`'.includes(c)) return null
    else {
      const start = word === null
      add(c, c, '*?['.includes(c) || (start && (c === '~' || c === '=')), c === '{' || c === '}')
      i++
    }
  }
  if (open || !endCommand()) return null
  return all.some(command => KEYWORDS.has(command.words[0]?.raw ?? '')) ? null : all

  /** The text of the double-quoted string from `j`, whether it expands, and the index past its closing quote; null when it is not closed or holds `$(` or a backtick. */
  function quoted(j: number): { text: string; dynamic: boolean; at: number } | null {
    let text = ''
    let dynamic = false
    while (j < source.length) {
      const c = source[j] as string
      if (c === '\\') {
        const n = source[j + 1]
        if (n === undefined) return null
        if (n !== '\n') text += '"\\$`'.includes(n) ? n : c + n
        j += 2
      } else if (c === '"') return { text, dynamic, at: j + 1 }
      else if (c === '`') return null
      else if (c === '$') {
        const length = parameter(j)
        const n = source[j + 1]
        if (length === 0 && n !== undefined && n !== '"' && !' \t\n'.includes(n)) return null
        text += source.slice(j, j + 1 + length)
        dynamic = true
        j += 1 + length
      } else {
        text += c
        j++
      }
    }
    return null
  }
}
