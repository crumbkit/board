// What a Bash command sends to GitHub, read from its text without running it,
// and the words a refusal says. Pure functions, so the tests can pin every word.

/**
 * The command a refusal names, followed by the action's name. Hooks and
 * scripts keep the `board call` form.
 */
export const BOARD_COMMAND = 'board call github.'

/** One word of a command: its text once quotes are removed, and its source as typed. */
export type Word = { text: string; raw: string; dynamic: boolean }

/** A write to GitHub that a command makes. */
export type Write = {
  /** The github action that sends the same content, or `api` for a gh write Board has no action for. */
  action: string
  /** What the command is, such as `gh pr merge`, for a write Board has no action for. */
  label?: string
  /** A sentence the refusal adds after the `Next:` step. */
  note?: string
  /** The directory it runs in, relative to the session's, as typed; empty for the session's own. */
  cd: string
  /** The same directory as the shell will see it, or null when a word in it is expanded by the shell. */
  dir: string | null
  /** `owner/repo` when the command names it; otherwise the checkout's remote decides. */
  repo?: string
  /** true for a gh write that names its repository in a form outside the allow-list `ghTarget` reads. */
  unread?: true
  /**
   * true for a gh write that names no repository, which gh sends where the
   * checkout, GH_REPO from the environment or GH_HOST decides.
   */
  unnamed?: true
  /** The remote a `git push` names, or the empty string for git's default. */
  remote?: string
  /** The `board` command that sends the same content. */
  next: string
}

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

/** Words a command may start with that run the rest as a command. */
const WRAPPERS = new Set(['env', 'command', 'exec', 'time', 'nohup'])
/** `gh pr` and `gh issue` flags that take no value, so the word after one is not its value. */
const GH_SWITCHES = [
  '-d', '--draft', '-f', '--fill', '--fill-first', '--fill-verbose', '-w', '--web', '-e', '--editor', '--edit-last',
  '--create-if-none', '--delete-last', '--yes', '--no-maintainer-edit', '--dry-run', '--remove-milestone',
]
/** The switches of the verbs that have more, and `gh api`'s, which differ: its `-f` takes a field. */
const SWITCHES: Record<string, string[]> = {
  'pr review': ['-a', '--approve', '-r', '--request-changes', '-c', '--comment'],
  'pr merge': ['-s', '--squash', '-m', '--merge', '-r', '--rebase', '--admin', '--auto', '--disable-auto', '--delete-branch'],
  'release create': ['--prerelease', '--latest', '--generate-notes', '--verify-tag', '--notes-from-tag'],
  'release edit': ['--prerelease', '--latest', '--verify-tag'],
  'issue edit': ['--remove-milestone', '--remove-type', '--remove-parent'],
}
/**
 * gh's flags that take a value, as far as the mod knows them. A flag in
 * neither this list nor the switches might be a switch, so the word after it
 * might be a positional argument.
 */
const VALUED = new Set([
  '-b', '--body', '-F', '--body-file', '-t', '--title', '-B', '--base', '-H', '--head', '-R', '--repo', '-a', '--assignee',
  '-l', '--label', '-m', '--milestone', '-p', '--project', '-r', '--reviewer', '-n', '--notes', '--notes-file', '--target',
  '-T', '--template', '-c', '--comment', '-s', '--subject', '-d', '--description', '--homepage', '--visibility',
  '--default-branch', '--discussion-category', '--type', '--parent', '--add-assignee', '--add-label', '--add-project',
  '--add-reviewer', '--add-topic', '--remove-assignee', '--remove-label', '--remove-project', '--remove-reviewer',
  '--remove-topic', '--match-head-commit', '--author-email', '-q', '--jq', '--cache', '-X', '--method', '-f', '--field',
  '--raw-field', '--input', '--hostname', '--preview',
])
const API_SWITCHES = new Set(['-i', '--include', '--paginate', '--silent', '--slurp', '--verbose'])
/**
 * The gh commands with no matching action that send text, and the flags that carry it. One of them with such
 * a flag is refused as a write Board has no action for. `gh repo create --push` and other commands that send
 * no text by flag are not read (see README.md).
 */
const TEXT: Record<string, string[]> = {
  'pr review': ['-b', '--body', '-F', '--body-file'],
  'pr merge': ['-b', '--body', '-t', '--subject', '-F', '--body-file'],
  'pr close': ['-c', '--comment'],
  'pr reopen': ['-c', '--comment'],
  'issue close': ['-c', '--comment'],
  'issue reopen': ['-c', '--comment'],
  'issue edit': ['-t', '--title', '-b', '--body', '-F', '--body-file'],
  'release edit': ['-t', '--title', '-n', '--notes', '-F', '--notes-file'],
  'repo edit': ['-d', '--description'],
}
/** `git` options that take the next word as their value. */
const GIT_VALUED = new Set(['-C', '-c', '--git-dir', '--work-tree', '--namespace', '--config-env'])
/** `git push` options that take the next word as their value. */
const PUSH_VALUED = new Set(['-o', '--push-option', '--repo', '--receive-pack', '--exec'])

/** A word as the shell would pass it, quoted for a command a refusal names. */
const quoted = (w: Word) => (w.dynamic || w.raw !== w.text ? w.raw : /^[\w@%+=:,./-]+$/.test(w.text) ? w.text : `'${w.text.replaceAll("'", `'\\''`)}'`)

/** A word's value after its first `at` characters, such as the `POST` of `-XPOST`. */
const rest = (w: Word, at: number): Word => {
  const text = w.text.slice(at)
  return { text, raw: w.raw === w.text ? text : quoted({ text, raw: text, dynamic: w.dynamic }), dynamic: w.dynamic }
}

/**
 * The flags and positional words after `start`, with gh's rule that a flag
 * not in `switches` takes a value, and every word after `--` positional.
 * `named` holds each flag's last value, and `seen` every flag with its value
 * in the order given. `unsure` says a flag the mod does not know took a URL
 * or a word the shell expands, which gh might read as a positional argument.
 */
function flags(
  words: Word[],
  start: number,
  switches: Set<string>,
): { named: Map<string, Word>; positional: Word[]; seen: [string, Word][]; unsure: boolean } {
  let unsure = false
  const named = new Map<string, Word>()
  const positional: Word[] = []
  const seen: [string, Word][] = []
  const set = (name: string, value: Word) => {
    named.set(name, value)
    seen.push([name, value])
  }
  for (let i = start; i < words.length; i++) {
    const w = words[i] as Word
    const t = w.text
    if (t === '--' && !w.dynamic) {
      positional.push(...words.slice(i + 1))
      break
    }
    if (!t.startsWith('-') || t === '-') positional.push(w)
    else if (t.includes('=') && t.startsWith('--')) set(t.slice(0, t.indexOf('=')), rest(w, t.indexOf('=') + 1))
    else if (switches.has(t)) set(t, { text: 'true', raw: 'true', dynamic: false })
    else if (!t.startsWith('--') && t.length > 2 && !switches.has(t.slice(0, 2))) set(t.slice(0, 2), rest(w, 2))
    else {
      const value = words[++i]
      if (value !== undefined) set(t, value)
      if (value !== undefined && !VALUED.has(t) && (value.dynamic || value.text.includes(':'))) unsure = true
    }
  }
  return { named, positional, seen, unsure }
}

/**
 * The placeholder for the repository of a pull request or issue that a gh
 * command does not name as a plain owner/name. It stays in the suggested
 * command for the agent to fill in.
 */
const REPO = '<owner>/<name>'

const pick = (named: Map<string, Word>, ...names: string[]) => names.map(n => named.get(n)).find(w => w !== undefined)

/** The `board` command for `action` with each given flag, and a placeholder for a missing required one. */
function command(action: string, given: [string, Word | string | undefined][]): string {
  const parts = given.flatMap(([flag, value]) =>
    value === undefined ? [] : [`--${flag} ${typeof value === 'string' ? value : quoted(value)}`],
  )
  return [`${BOARD_COMMAND}${action}`, ...parts].join(' ')
}

/** The text a gh command gives by `--<name>` or `--<name>-file`, as a word to pass on. */
function text(named: Map<string, Word>, name: 'body' | 'notes'): Word | string | undefined {
  const file = pick(named, '-F', `--${name}-file`)
  if (file !== undefined) return file.text === '-' ? `<${name}>` : `"$(cat ${quoted(file)})"`
  return pick(named, name === 'body' ? '-b' : '-n', `--${name}`)
}

const body = (named: Map<string, Word>) => text(named, 'body')

/** A plain owner/name, the shape of board_plugin::shape::Repository. */
const PLAIN = /^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+$/

/**
 * A pull request or issue URL the mod reads: https on github.com, with no
 * userinfo, port or `www.`, and any path after the number, such as `/files`.
 */
const URL = /^https:\/\/github\.com\/([A-Za-z0-9-]+\/[A-Za-z0-9._-]+)\/(?:pull|issues)\/(\d+)(?:[/?#].*)?$/

/** The number a gh command names by number or URL, or a placeholder. */
function number(w: Word | undefined): string {
  const text = w?.text ?? ''
  const found = URL.exec(text) ?? /^#?(\d+)$/.exec(text)
  return found ? (found[found.length - 1] as string) : '<number>'
}

/** The plain owner/name a word holds, or undefined when the shell expands it or it holds anything else. */
const fixed = (w: Word): string | undefined => (!w.dynamic && PLAIN.test(w.text) ? w.text : undefined)

/** The fields of a gh write that say whether, and how, it names its repository. */
const target = (repo: string | undefined, named: boolean) =>
  repo !== undefined ? { repo } : named ? { unread: true as const } : { unnamed: true as const }

/**
 * The repository a gh command names, or undefined when it does not name
 * exactly one in a form the mod reads. The allow-list is `-R <owner>/<name>`
 * or `--repo <owner>/<name>`, a pull request or issue URL that URL reads, and
 * a fixed `GH_REPO=<owner>/<name>` before gh; each `sources` entry is one
 * place the command names a repository. Two places, any other spelling (such
 * as `-R=a/b`, `git@github.com:a/b` or a `www.` URL), a value the shell
 * expands and a command that sets GH_HOST all name none, since gh may then
 * write elsewhere than the mod would check.
 */
function ghTarget(sources: Word[], read: (w: Word) => string | undefined, ghHost: boolean): string | undefined {
  const only = sources.length === 1 ? sources[0] : undefined
  return ghHost || only === undefined ? undefined : read(only)
}

/**
 * The write a `gh` command makes, or null when it makes none. `env` holds
 * each `GH_REPO=` before it, and `ghHost` says the command sets GH_HOST, so
 * no repository it names is read.
 */
function ghWrite(words: Word[], cd: Place, env: Word[], ghHost: boolean): Write | null {
  const [group, verb] = [words[1]?.text, words[2]?.text]
  const key = `${group} ${verb}`
  const switches = new Set(group === 'api' ? API_SWITCHES : [...GH_SWITCHES, ...(SWITCHES[key] ?? [])])
  const { named, positional, seen, unsure } = flags(words, group === 'api' ? 2 : 3, switches)
  if (group === 'api') return apiWrite(named, seen, positional[0], cd, env, ghHost || unsure, unsure)
  // A pull request or issue named by URL, or by a word the shell expands, names its repository; gh prefers it
  // to -R. A number or a branch, which cannot hold `:`, names none.
  const selector = positional[0]
  const url = (group === 'pr' || group === 'issue') && selector !== undefined && (selector.dynamic || selector.text.includes(':'))
  const sources = [...seen.filter(([name]) => name === '-R' || name === '--repo').map(([, w]) => w), ...(url ? [selector] : []), ...env]
  const repo = ghTarget(sources, w => (w === selector ? (w.dynamic ? undefined : URL.exec(w.text)?.[1]) : fixed(w)), ghHost)
  // A flag that may have taken a positional argument leaves the repository unknown, as if the command named none.
  const at = { ...cd, ...(unsure ? { unnamed: true as const } : target(repo, sources.length > 0)) }
  const title = pick(named, '-t', '--title')
  if (group === 'pr' && verb === 'create') {
    const base = pick(named, '-B', '--base')
    const draft = pick(named, '-d', '--draft') === undefined ? undefined : 'true'
    const next = command('pr-create', [['title', title ?? '<title>'], ['body', body(named) ?? '<body>'], ['base', base], ['draft', draft]])
    const head = pick(named, '-H', '--head')
    const note = head === undefined ? {} : { note: ` It opens the pull request from the branch checked out, not from ${quoted(head)}.` }
    return { action: 'pr-create', ...at, next, ...note }
  }
  if (group === 'pr' && verb === 'edit') {
    const next = command('pr-edit', [['number', number(positional[0])], ['repo', repo ?? REPO], ['title', title], ['body', body(named)]])
    return { action: 'pr-edit', ...at, next }
  }
  if ((group === 'pr' || group === 'issue') && verb === 'comment') {
    const next = command('comment', [['number', number(positional[0])], ['repo', repo ?? REPO], ['body', body(named) ?? '<body>']])
    return { action: 'comment', ...at, next }
  }
  if (group === 'issue' && verb === 'create') {
    return { action: 'issue-create', ...at, next: command('issue-create', [['title', title ?? '<title>'], ['body', body(named) ?? '<body>']]) }
  }
  if (group === 'release' && verb === 'create') {
    const files = positional.length > 1
    const next = command('release-create', [
      ['tag', positional[0] ?? '<tag>'],
      ['title', title],
      ['notes', text(named, 'notes') ?? '<notes>'],
      ['assets', files ? '<directory>' : undefined],
    ])
    const note = files ? { note: ' It uploads every file directly inside the --assets directory, so put the files to publish in a directory of their own.' } : {}
    return { action: 'release-create', ...at, next, ...note }
  }
  if (TEXT[key]?.some(flag => named.has(flag))) return { action: 'api', label: `gh ${key}`, ...at, next: '' }
  return null
}

/**
 * The write a `gh api` call makes: a method other than GET, or fields without
 * a method, which gh sends as POST. Its repository is read from a literal
 * `repos/<owner>/<name>/...` path, or from one fixed `GH_REPO=` for a path of
 * `{owner}/{repo}`, which gh fills from it; `--hostname` or `ghHost` makes
 * such a repository unread. Any other path, such as a full URL,
 * `repositories/<id>` or one the shell expands, names none. A graphql call
 * is a write naming none when its query may hold a mutation.
 */
function apiWrite(
  named: Map<string, Word>,
  seen: [string, Word][],
  endpoint: Word | undefined,
  cd: Place,
  env: Word[],
  ghHost: boolean,
  unsure: boolean,
): Write | null {
  const method = (pick(named, '-X', '--method')?.text ?? '').toUpperCase()
  const fields = ['-f', '-F', '--field', '--raw-field', '--input'].some(f => named.has(f))
  if (endpoint === undefined || method === 'GET' || method === 'HEAD' || (method === '' && !fields)) return null
  const path = endpoint.text.replace(/^\//, '')
  const none: Write = { ...cd, action: 'api', label: 'gh api', next: '', unnamed: true }
  if (!endpoint.dynamic && path === 'graphql') return mutates(named, seen) ? { ...none, label: 'gh api graphql' } : null
  const found = /^repos\/([^/]+)\/([^/]+)(\/.*)?$/.exec(path)
  if (found === null || endpoint.dynamic || unsure) return none
  const [owner, name, rest = ''] = found.slice(1) as [string, string, string?]
  const placeholders = owner === '{owner}' && name === '{repo}'
  const sources = placeholders ? env : [endpoint, ...env]
  const literal = (w: Word) => (w === endpoint ? fixed({ ...w, text: `${owner}/${name}` }) : fixed(w))
  const repo = ghTarget(sources, literal, ghHost || named.has('--hostname'))
  const at = { ...cd, ...target(repo, sources.length > 0) }
  const verb = method || 'POST'
  const numbered = /^\/(pulls|issues)\/(\d+)(\/comments)?$/.exec(rest)
  if (verb === 'POST' && rest === '/pulls') return { action: 'pr-create', ...at, next: command('pr-create', [['title', '<title>'], ['body', '<body>']]) }
  if (verb === 'POST' && rest === '/releases') {
    return { action: 'release-create', ...at, next: command('release-create', [['tag', '<tag>'], ['notes', '<notes>']]) }
  }
  if (verb === 'POST' && rest === '/issues') return { action: 'issue-create', ...at, next: command('issue-create', [['title', '<title>'], ['body', '<body>']]) }
  if (verb === 'PATCH' && numbered?.[1] === 'pulls' && !numbered[3]) {
    return { action: 'pr-edit', ...at, next: command('pr-edit', [['number', numbered[2]], ['repo', repo ?? REPO], ['title', '<title>']]) }
  }
  if (verb === 'POST' && numbered?.[1] === 'issues' && numbered[3]) {
    return { action: 'comment', ...at, next: command('comment', [['number', numbered[2]], ['repo', repo ?? REPO], ['body', '<body>']]) }
  }
  return { action: 'api', label: 'gh api', ...at, next: '' }
}

/**
 * Whether a graphql call's query may hold a mutation, which names its
 * repository by node id: a query that says `mutation`, one read from a file
 * by `-F query=@...` or `--input`, and any field the shell expands.
 */
function mutates(named: Map<string, Word>, seen: [string, Word][]): boolean {
  if (named.has('--input')) return true
  const given = seen.filter(([name]) => ['-f', '-F', '--field', '--raw-field'].includes(name))
  return given.some(
    ([name, w]) => w.dynamic || /\bmutation\b/.test(w.text) || ((name === '-F' || name === '--field') && w.text.startsWith('query=@')),
  )
}

/** The write a `git` command makes, or null when it is not a push. */
function gitWrite(words: Word[], cd: Place): Write | null {
  let i = 1
  let at = cd
  for (; i < words.length && words[i]?.text.startsWith('-'); i++) {
    const t = words[i]?.text as string
    // Another repository or work tree than the directory's own leaves the remote unknown.
    if (/^--(git-dir|work-tree)(=|$)/.test(t)) at = { ...at, dir: null }
    if (GIT_VALUED.has(t)) {
      if (t === '-C') at = move(at, words[i + 1])
      i++
    }
  }
  if (words[i]?.text !== 'push') return null
  let repo = ''
  let tags = false
  let deletes = false
  const positional: Word[] = []
  for (let j = i + 1; j < words.length; j++) {
    const w = words[j] as Word
    const t = w.text
    if (t === '--repo' || t.startsWith('--repo=')) repo = t === '--repo' ? (words[j + 1]?.text ?? '') : t.slice(7)
    if (PUSH_VALUED.has(t)) j++
    else if (t === '--tags' || t === '--follow-tags') tags = true
    else if (t === '--delete' || t === '-d') deletes = true
    else if (!t.startsWith('-')) positional.push(w)
  }
  const [first, ...refspecs] = positional
  const remote = first === undefined ? repo : first.dynamic ? '' : first.text
  // A refspec with an empty source, such as `:refs/tags/v1`, deletes its destination.
  if (deletes || refspecs.some(w => w.text.startsWith(':'))) {
    return { action: 'push', ...at, remote, next: `${BOARD_COMMAND}push`, note: ' Board never deletes tags or branches.' }
  }
  const keyword = refspecs.findIndex(w => w.text === 'tag')
  const named = keyword >= 0 ? refspecs[keyword + 1] : refspecs.find(w => w.text.includes('refs/tags/'))
  if (tags || named !== undefined) {
    const name = named === undefined || named.dynamic ? '<name>' : named.text.replace(/^.*refs\/tags\//, '')
    const next = command('tag', [['name', name], ['target', '<40-hex sha>'], ['message', '<message>']])
    return { action: 'tag', ...at, remote, next }
  }
  return { action: 'push', ...at, remote, next: `${BOARD_COMMAND}push` }
}

/** Where a command runs: as typed, and as the shell sees it. */
type Place = { cd: string; dir: string | null }

/** `next` relative to `base`; an absolute `next` replaces it. */
const join = (base: string, next: string) => (next.startsWith('/') || next.startsWith('~') || base === '' ? next : `${base}/${next}`)

/** The place `cd <word>` or `git -C <word>` moves to from `from`. */
const move = (from: Place, word: Word | undefined): Place =>
  word === undefined
    ? from
    : { cd: join(from.cd, word.raw), dir: word.dynamic || from.dir === null ? null : join(from.dir, word.text) }

/**
 * Every write to GitHub `source` makes, in order: `git push`, `gh pr
 * create|edit|comment`, `gh issue create|comment`, `gh release create`, the gh commands in TEXT
 * with text to send, and `gh api` calls that write to a repository. `cd
 * <dir>` moves the commands after it, until the end of a subshell it is in. `null` when
 * the text cannot be read as a command, such as an unclosed quote.
 */
export function writes(source: string): Write[] | null {
  // Most commands name neither tool, and cost no parse.
  if (!/\b(git|gh)\b/.test(source)) return []
  const all = segments(source)
  if (all === null) return null
  const found: Write[] = []
  // GH_HOST anywhere may send gh to another host than the mod reads.
  const ghHost = /\bGH_HOST\b/.test(source)
  // How many GH_REPO= stand before a command, and which writes gh makes.
  let assigned = 0
  const gh: Write[] = []
  let cd: Place = { cd: '', dir: '' }
  // The place before each open subshell, which its end restores.
  const outer: Place[] = []
  for (const segment of all) {
    const bound = segment.length === 1 ? segment[0]?.raw : undefined
    if (bound === '(' || bound === ')') {
      cd = bound === '(' ? (outer.push(cd), cd) : (outer.pop() ?? cd)
      continue
    }
    let words = segment
    let here = cd
    // Each GH_REPO= before gh, which names a repository as -R does.
    const env: Word[] = []
    while (words[0] !== undefined && (WRAPPERS.has(words[0].text) || /^[A-Za-z_]\w*=/.test(words[0].text))) {
      const first = words[0]
      if (/^GIT_(DIR|WORK_TREE)=/.test(first.text)) here = { ...here, dir: null }
      if (first.text.startsWith('GH_REPO=')) env.push({ ...first, text: first.text.slice(8), raw: first.raw.slice(8) })
      words = words.slice(1)
    }
    assigned += env.length
    const head = words[0]
    if (head === undefined || head.dynamic) continue
    if (head.text === 'cd') cd = move(cd, words[1])
    const write = head.text === 'git' ? gitWrite(words, here) : head.text === 'gh' ? ghWrite(words, here, env, ghHost) : null
    if (write !== null) found.push(write)
    if (write !== null && head.text === 'gh') gh.push(write)
  }
  // GH_REPO set any other way, such as by `export`, may send every gh write elsewhere than the mod reads.
  if ((source.match(/\bGH_REPO\b/g) ?? []).length > assigned) {
    for (const write of gh) {
      delete write.repo
      delete write.unnamed
      write.unread = true
    }
  }
  return found
}

/**
 * The text of each fenced block and inline code span in Markdown `text`:
 * the fenced blocks first, then the spans outside them. Prose outside code
 * is not returned.
 */
export function codeIn(text: string): string[] {
  const code: string[] = []
  const rest = text.replace(/^[ \t]*(`{3,}|~{3,})[^\n]*\n([\s\S]*?)^[ \t]*\1[ \t]*$/gm, (_, _fence, body: string) => {
    code.push(body)
    return ''
  })
  for (const span of rest.matchAll(/(`+)([^`][\s\S]*?)\1(?!`)/g)) code.push(span[2] ?? '')
  return code
}

/** What the board command a refusal names does, beyond sending the same content. */
const SCOPE: Record<string, string> = {
  push: ` It pushes the branch checked out to origin. It sends no tags, and \`${BOARD_COMMAND}tag\` sends a new one.`,
  tag: ' It creates a new tag at a commit on the default branch, and never moves or deletes one.',
}

/** The forms in which a gh command names a repository that the mod reads. */
const FORMS =
  '`-R <owner>/<name>` or `--repo <owner>/<name>`, a `https://github.com/<owner>/<name>/pull/<n>` or `/issues/<n>` URL, ' +
  'a fixed `GH_REPO=<owner>/<name>` before gh, or a `gh api repos/<owner>/<name>/...` path, or `repos/{owner}/{repo}/...` ' +
  'with a fixed `GH_REPO=` before gh, in one place and with no GH_HOST'

/**
 * The reason the model reads for a gh write whose repository the mod cannot
 * read: one that names it off the allow-list, refused whatever the boundaries
 * say, or one that names none in a checkout a boundary covers. It gives the
 * forms the mod reads and the board command that sends the same content.
 */
export function required(write: Write): string {
  const where = write.cd === '' ? '' : `cd ${write.cd} && `
  const what = write.action === 'api' ? `This ${write.label ?? 'gh'} call writes` : `This gh command sends content that github.${write.action} sends`
  const head =
    `github::repo::required: ${what} to GitHub, but the mod cannot read which repository, so it cannot check whether a boundary covers it. ` +
    `It reads ${FORMS}.`
  // gh repo edit takes no -R, so only GH_REPO names its repository.
  if (write.label === 'gh repo edit') return `${head} Next: run it again with \`GH_REPO=<owner>/<name>\` before gh, since gh repo edit takes no -R.`
  const board = write.next === '' ? '' : `, or run \`${where}${write.next}\``
  return `${head} Next: run it again naming its repository one of those ways${board}.${write.note ?? ''}`
}

/** The reason the model reads for a refused write: what it sends where, and the `Next:` step. */
export function refusal(write: Write, to: string): string {
  const where = write.cd === '' ? '' : `cd ${write.cd} && `
  const what =
    write.action === 'push'
      ? 'This git push sends commits'
      : write.action === 'tag'
        ? 'This git push sends a tag'
        : write.action === 'api'
        ? `This ${write.label ?? 'gh'} call writes`
        : `This gh command sends content that github.${write.action} sends`
  const head = `${what} to ${to}, which a boundary in the personal board covers. Content for it goes through Board, which has the boundary check it first.`
  if (write.action === 'api') {
    return (
      `${head} Board has no action for this write. Next: send it with one of \`${BOARD_COMMAND}push\`, ` +
      '`pr-create`, `pr-edit`, `comment`, `issue-create`, `tag` or `release-create` if one fits, or ask the owner how to send it.'
    )
  }
  const scope = SCOPE[write.action] ?? ''
  return `${head} Next: run \`${where}${write.next}\`.${scope}${write.note ?? ''}`
}
