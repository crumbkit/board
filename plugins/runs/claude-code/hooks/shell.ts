// Tells a Bash call that runs `gh pr create` from one that mentions it. It
// reads only as much shell as that takes: where quotes, comments and heredocs
// end, and where a command starts.

/** Words that may stand before a command's name. */
const BEFORE = ['if', 'then', 'elif', 'else', 'while', 'until', 'do', '!', '{', 'time', 'command', 'exec', 'env']
/** Flags with which `gh pr create` opens nothing itself. */
const OPENS_NONE = ['--help', '-h', '--dry-run', '--web', '-w']

/** The words of each command `text` runs, those in substitutions included. Throws when a quote, substitution or heredoc never ends. */
function commands(text: string): string[][] {
  const found: string[][] = []
  const heredocs: { end: string; tabs: boolean }[] = []
  let at = 0

  const until = (end: string) => {
    const to = text.indexOf(end, at)
    if (to < 0) throw new Error(`no closing ${end}`)
    const inner = text.slice(at, to)
    at = to + end.length
    return inner
  }
  const opens = () => (text.startsWith('$(', at) ? ')' : text[at] === '`' ? '`' : undefined)
  const substitution = (close: string) => {
    at += close === ')' ? 2 : 1
    script(close)
  }
  /** Reads to the closing `quote`, past escapes, and into substitutions inside double quotes. */
  const quoted = (quote: string) => {
    let inner = ''
    for (;;) {
      const close = quote === '"' ? opens() : undefined
      if (at >= text.length) throw new Error(`no closing ${quote}`)
      if (close !== undefined) substitution(close)
      else if (text[at] === quote) {
        at++
        return inner
      } else {
        if (text[at] === '\\') at++
        inner += text[at++] ?? ''
      }
    }
  }
  const skipHeredocs = () => {
    for (const { end, tabs } of heredocs.splice(0)) {
      for (let line; line !== end; ) {
        if (at >= text.length) throw new Error(`no closing ${end}`)
        const to = text.indexOf('\n', at)
        line = text.slice(at, to < 0 ? undefined : to)
        if (tabs) line = line.replace(/^\t+/, '')
        at = to < 0 ? text.length : to + 1
      }
    }
  }

  function script(close?: string) {
    let words: string[] = []
    let word: string | undefined
    const endWord = () => {
      if (word !== undefined) words.push(word)
      word = undefined
    }
    const endCommand = () => {
      endWord()
      if (words.length > 0) found.push(words)
      words = []
    }
    while (at < text.length) {
      const c = text[at]!
      const inner = c === close ? undefined : opens()
      if (c === close) {
        at++
        return endCommand()
      }
      if (inner !== undefined) {
        word ??= ''
        substitution(inner)
        continue
      }
      const heredoc = /^<<(-?)[ \t]*(?!<)(['"\\]?)([\w.-]+)['"]?/.exec(text.slice(at, at + 200))
      if (heredoc !== null) {
        endWord()
        at += heredoc[0].length
        heredocs.push({ end: heredoc[3]!, tabs: heredoc[1] === '-' })
        continue
      }
      at++
      if (c === '\\') {
        if (text[at] !== '\n') word = (word ?? '') + (text[at] ?? '')
        at++
      } else if (c === "'") word = (word ?? '') + until("'")
      else if (c === '"') word = (word ?? '') + quoted('"')
      else if (c === '$' && text[at] === "'") {
        at++
        word = (word ?? '') + quoted("'")
      } else if (c === '<' && text.startsWith('<<', at)) at += 2
      else if (c === '#' && word === undefined) at += text.slice(at).search(/\n|$/)
      else if (c === ' ' || c === '\t') endWord()
      else if (c === '(') {
        endCommand()
        script(')')
      } else if ('\n;&|)'.includes(c)) {
        endCommand()
        if (c === '\n') skipHeredocs()
      } else word = (word ?? '') + c
    }
    if (close !== undefined || heredocs.length > 0) throw new Error(`no closing ${close}`)
    endCommand()
  }

  script()
  return found
}

/** Whether a shell given `text` would run `gh pr create`. Text it cannot read counts as no. */
export function opensPullRequest(text: string): boolean {
  if (!/\bgh\b/.test(text)) return false
  try {
    return commands(text).some(words => {
      const [gh, pr, create, ...rest] = words.slice(words.findIndex(word => !BEFORE.includes(word) && !/^\w+=/.test(word)))
      return gh === 'gh' && pr === 'pr' && create === 'create' && !rest.some(word => OPENS_NONE.includes(word))
    })
  } catch {
    return false
  }
}
