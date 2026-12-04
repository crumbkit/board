import { TEXT, WRAPPERS, ghWrite, move } from './command'
import type { Place, Word, Write } from './command'
import { chain } from './shell'
import type { Token } from './shell'

// What the mod reads, in a checkout a boundary covers, as the one repository
// a gh write names. register.ts refuses a write there unless this reads one,
// and checks the write against it. Outside such a checkout, and when board
// fails, only main's check in command.ts applies (decision
// /projects/board/decisions/20261204T1706Z-ce5d; README.md says why).
//
// The reading is positive: a write names a repository only when every word
// is one the mod understands and exactly one place names a plain
// owner/name. Anything else, such as a flag the mod does not know, `--`, an
// unquoted expansion or GH_HOST before gh, leaves the repository unread.

/**
 * The flags gh 2.103.0 lists for each command the mod reads, apart from
 * `--help` and `-R`/`--repo`: switches take no value and valued flags take
 * the next word. A flag in neither list, `--help` included, makes the
 * repository unread.
 */
const FLAGS: Record<string, { switches: string[]; valued: string[] }> = {
  'pr create': {
    switches: ['-d', '--draft', '--dry-run', '-e', '--editor', '-f', '--fill', '--fill-first', '--fill-verbose', '--no-maintainer-edit', '-w', '--web'],
    valued: ['-a', '--assignee', '--attach', '-B', '--base', '-b', '--body', '-F', '--body-file', '-H', '--head', '-l', '--label', '-m', '--milestone', '-p', '--project', '--recover', '-r', '--reviewer', '-T', '--template', '-t', '--title'],
  },
  'pr edit': {
    switches: ['--remove-milestone'],
    valued: ['--add-assignee', '--add-label', '--add-project', '--add-reviewer', '--attach', '-B', '--base', '-b', '--body', '-F', '--body-file', '-m', '--milestone', '--remove-assignee', '--remove-label', '--remove-project', '--remove-reviewer', '-t', '--title'],
  },
  'pr comment': {
    switches: ['--create-if-none', '--delete-last', '--edit-last', '-e', '--editor', '-w', '--web', '--yes'],
    valued: ['--attach', '-b', '--body', '-F', '--body-file'],
  },
  'issue create': {
    switches: ['-e', '--editor', '-w', '--web'],
    valued: ['-a', '--assignee', '--attach', '--blocked-by', '--blocking', '-b', '--body', '-F', '--body-file', '-l', '--label', '-m', '--milestone', '--parent', '-p', '--project', '--recover', '-T', '--template', '-t', '--title', '--type'],
  },
  'issue comment': {
    switches: ['--create-if-none', '--delete-last', '--edit-last', '-e', '--editor', '-w', '--web', '--yes'],
    valued: ['--attach', '-b', '--body', '-F', '--body-file'],
  },
  'release create': {
    switches: ['-d', '--draft', '--fail-on-no-commits', '--generate-notes', '--latest', '--notes-from-tag', '-p', '--prerelease', '--verify-tag'],
    valued: ['--discussion-category', '-n', '--notes', '-F', '--notes-file', '--notes-start-tag', '--target', '-t', '--title'],
  },
  'pr review': {
    switches: ['-a', '--approve', '-c', '--comment', '-r', '--request-changes'],
    valued: ['-b', '--body', '-F', '--body-file'],
  },
  'pr merge': {
    switches: ['--admin', '--auto', '-d', '--delete-branch', '--disable-auto', '-m', '--merge', '-r', '--rebase', '-s', '--squash'],
    valued: ['-A', '--author-email', '-b', '--body', '-F', '--body-file', '--match-head-commit', '-t', '--subject'],
  },
  'pr close': {
    switches: ['-d', '--delete-branch'],
    valued: ['-c', '--comment'],
  },
  'pr reopen': {
    switches: [],
    valued: ['-c', '--comment'],
  },
  'issue close': {
    switches: [],
    valued: ['-c', '--comment', '--duplicate-of', '-r', '--reason'],
  },
  'issue reopen': {
    switches: [],
    valued: ['-c', '--comment'],
  },
  'issue edit': {
    switches: ['--remove-milestone', '--remove-parent', '--remove-type'],
    valued: ['--add-assignee', '--add-blocked-by', '--add-blocking', '--add-label', '--add-project', '--add-sub-issue', '--attach', '-b', '--body', '-F', '--body-file', '-m', '--milestone', '--parent', '--remove-assignee', '--remove-blocked-by', '--remove-blocking', '--remove-label', '--remove-project', '--remove-sub-issue', '-t', '--title', '--type'],
  },
  'release edit': {
    switches: ['--draft', '--latest', '--prerelease', '--verify-tag'],
    valued: ['--discussion-category', '-n', '--notes', '-F', '--notes-file', '--tag', '--target', '-t', '--title'],
  },
  'repo edit': {
    switches: ['--accept-visibility-change-consequences', '--allow-forking', '--allow-update-branch', '--delete-branch-on-merge', '--enable-advanced-security', '--enable-auto-merge', '--enable-discussions', '--enable-issues', '--enable-merge-commit', '--enable-projects', '--enable-rebase-merge', '--enable-secret-scanning', '--enable-secret-scanning-push-protection', '--enable-squash-merge', '--enable-wiki', '--template'],
    valued: ['--add-topic', '--default-branch', '-d', '--description', '-h', '--homepage', '--remove-topic', '--squash-merge-commit-message', '--visibility'],
  },
  'api': {
    switches: ['--allow-escape-sequences', '-i', '--include', '--paginate', '--silent', '--slurp', '--verbose'],
    valued: ['--cache', '-F', '--field', '-H', '--header', '--hostname', '--input', '-q', '--jq', '-X', '--method', '-p', '--preview', '-f', '--raw-field', '-t', '--template'],
  },
}

/**
 * For each gh command in FLAGS that writes only some content, the flags that
 * carry no free text: switches, enums, and names of things that must already
 * exist, such as a label. Any other flag on such a command, including one gh
 * adds later, makes it a write that must name its repository.
 */
const NO_TEXT: Record<string, string[]> = {
  'pr review': ['-a', '--approve', '-r', '--request-changes', '-c', '--comment'],
  'pr merge': ['--admin', '--auto', '-d', '--delete-branch', '--disable-auto', '-m', '--merge', '-r', '--rebase', '-s', '--squash', '--match-head-commit'],
  'pr close': ['-d', '--delete-branch'],
  'pr reopen': [],
  'issue close': ['-r', '--reason'],
  'issue reopen': [],
  'issue edit': [
    '--remove-milestone', '--remove-parent', '--remove-type', '--add-assignee', '--remove-assignee', '--add-label', '--remove-label',
    '--add-project', '--remove-project', '-m', '--milestone', '--type',
  ],
  'release edit': ['--draft', '--latest', '--prerelease', '--verify-tag'],
  'repo edit': [
    '--accept-visibility-change-consequences', '--allow-forking', '--allow-update-branch', '--delete-branch-on-merge',
    '--enable-advanced-security', '--enable-auto-merge', '--enable-discussions', '--enable-issues', '--enable-merge-commit',
    '--enable-projects', '--enable-rebase-merge', '--enable-secret-scanning', '--enable-secret-scanning-push-protection',
    '--enable-squash-merge', '--enable-wiki', '--template', '--default-branch', '--visibility', '--squash-merge-commit-message',
    '--remove-topic',
  ],
}

/** The board action of each gh command that always writes. */
const ACTIONS: Record<string, string> = {
  'pr create': 'pr-create',
  'pr edit': 'pr-edit',
  'pr comment': 'comment',
  'issue comment': 'comment',
  'issue create': 'issue-create',
  'release create': 'release-create',
}

/** gh's aliases of the commands it reads, as gh 2.103.0 lists them. */
const ALIASES: Record<string, string> = {
  'pr new': 'pr create',
  'issue new': 'issue create',
  'release new': 'release create',
  'pr ls': 'pr list',
  'pr co': 'pr checkout',
  'issue ls': 'issue list',
  'release ls': 'release list',
  'repo ls': 'repo list',
  'run ls': 'run list',
  'workflow ls': 'workflow list',
  'gist ls': 'gist list',
  'label ls': 'label list',
  'config ls': 'config list',
  'cache ls': 'cache list',
  'secret ls': 'secret list',
  'variable ls': 'variable list',
}

/**
 * gh commands that only read, or that change state but send no content, such
 * as rerunning a workflow run, by group and verb. In a checkout a boundary
 * covers, a gh command that is neither one of these nor a command in FLAGS
 * is refused as unread, since it may send content.
 */
const READS = new Set([
  'pr view', 'pr list', 'pr status', 'pr checks', 'pr diff', 'pr checkout',
  'issue view', 'issue list', 'issue status',
  'release view', 'release list', 'release download',
  'repo view', 'repo list', 'repo clone',
  'run view', 'run list', 'run watch', 'run download', 'run rerun', 'run cancel', 'pr ready',
  'workflow view', 'workflow list',
  'auth status', 'auth token',
  'config get', 'config list', 'alias list', 'extension list', 'label list', 'cache list',
  'gist view', 'gist list', 'secret list', 'variable list', 'variable get',
  'ruleset list', 'ruleset view', 'ruleset check', 'org list', 'project list', 'project view',
])

/**
 * gh commands that read whatever follows them, by their first word, since
 * gh finds these commands before it reads the words after them. A help call
 * is not among them: rule 2 refuses it in a covered checkout like any
 * command the allow-list does not read. `--version` is a root flag, which gh
 * strips before it finds the command, so it is a read only alone.
 */
const READ_GROUPS = new Set(['version', 'status', 'browse', 'completion', 'search', 'licenses'])

/**
 * gh 2.103.0's built-in command groups. With the leaf commands api and copilot and READ_GROUPS, they are
 * gh's built-in top-level commands; any other first word is a user alias or
 * an extension, which gh expands into a command the mod cannot see.
 */
const GROUPS = new Set([
  'agent-task', 'alias', 'attestation', 'auth', 'cache', 'codespace', 'config', 'discussion', 'extension', 'gist', 'gpg-key',
  'issue', 'label', 'org', 'pr', 'preview', 'project', 'release', 'repo', 'ruleset', 'run', 'secret', 'skill', 'ssh-key',
  'variable', 'workflow',
])

/** A plain owner/name, the shape of board_plugin::shape::Repository, with no `.` or `..` as the name, which GitHub does not allow. */
const PLAIN = /^[A-Za-z0-9-]+\/(?!\.\.?$)[A-Za-z0-9._-]+$/

/** A pull request or issue URL: https on github.com, with no userinfo, port or `www.`, no `.` or `..` as the name, and nothing after the number. */
const URL = /^https:\/\/github\.com\/([A-Za-z0-9-]+\/(?!\.\.?\/)[A-Za-z0-9._-]+)\/(?:pull|issues)\/\d+$/

/** Flags that link another issue, by number or by URL in any repository: issue edit's, issue create's `--parent`, `--blocked-by` and `--blocking`, and issue close's `--duplicate-of`, as gh 2.103.0 lists them. */
const RELATIONS = [
  '--parent', '--add-sub-issue', '--remove-sub-issue', '--add-blocked-by', '--remove-blocked-by', '--add-blocking', '--remove-blocking',
  '--blocked-by', '--blocking', '--duplicate-of',
]

/** Whether the shell passes `w` as one word: it is literal, or one double-quoted string. */
const whole = (w: Word) => !w.dynamic || /^"(?:[^"\\]|\\.)*"$/s.test(w.raw)

/** The plain owner/name a literal word holds, or undefined. */
const plain = (w: Word | undefined) => (w !== undefined && !w.dynamic && PLAIN.test(w.text) ? w.text : undefined)

/**
 * A gh word in a command's text: `gh` or a path ending in `/gh`, standing
 * alone or after `=`, a quote or a shell operator, as the start of a command
 * or inside a quoted argument.
 */
const GH = /(?:^|[\s;&|()<>'"`={}/])gh(?=$|[\s;&|()<>'"`}])/

/** Commands that run their arguments as a command or a script, so a gh word among them may run. */
const RUNNERS = new Set(['bash', 'sh', 'zsh', 'dash', 'ksh', 'fish', 'eval', 'source', '.', 'alias', 'xargs', 'sudo', 'doas', 'nice', 'timeout', 'watch', 'parallel', 'ssh'])

/** Whether a word is gh itself: `gh`, or a path that ends in `/gh`. */
const isGh = (w: Word) => w.text === 'gh' || w.text.endsWith('/gh')

/**
 * Each gh write in `source` in order, with `repo` only when the mod reads the
 * one repository it names. A command with no gh word has none. A command
 * with one that is not a plain chain of simple commands (shell.ts), or whose
 * gh command holds an expansion, a brace or a redirection, or that hides gh
 * in a command that runs another, is one write the mod cannot read, marked
 * `shape`.
 */
export function named(source: string): Write[] {
  if (!GH.test(source.replace(/\\\n/g, ''))) return []
  const all = chain(source)
  const shape = (at: Place, words: Word[] = []): Write => ({
    ...at,
    action: ghWrite(words, at)?.action ?? 'api',
    label: 'gh',
    next: '',
    unknown: true,
    shape: true,
  })
  if (all === null) return [shape({ cd: '', dir: '' })]
  const found: Write[] = []
  let cd: Place = { cd: '', dir: '' }
  for (const { words: tokens, redirected } of all) {
    let words: Token[] = tokens
    // GH_REPO and GH_HOST count only as assignments before gh, as the shell passes them to it.
    const env: Word[] = []
    let host = false
    while (words[0] !== undefined && (WRAPPERS.has(words[0].text) || /^[A-Za-z_]\w*=/.test(words[0].raw))) {
      const first = words[0]
      if (first.text.startsWith('GH_REPO=')) env.push({ ...first, text: first.text.slice(8) })
      if (first.text.startsWith('GH_HOST=')) host = true
      words = words.slice(1)
    }
    const head = words[0]
    if (head !== undefined && !head.dynamic && isGh(head)) {
      const gh = [{ ...head, text: 'gh' }, ...words.slice(1)]
      if (redirected || tokens.some(w => w.dynamic || w.braced)) found.push(shape(cd, gh))
      else found.push(...read(gh, cd, env, host))
      continue
    }
    const hidden = tokens.some(w => GH.test(w.text))
    if (tokens.some(isGh) || (hidden && (head === undefined || head.dynamic || RUNNERS.has(head.text)))) {
      found.push(shape(cd))
      continue
    }
    if (head?.text === 'cd') cd = move(cd, words[1])
  }
  return found
}

/**
 * The writes gh `words` make, each with the repository it names when the
 * mod reads exactly one, or none for a read. A command the mod does not know
 * to be a read is a write that names no repository it reads: `gh` alone, a
 * first word outside gh's built-in commands (a user alias or an extension),
 * a built-in group with no verb, an unknown verb or built-in alias, an
 * expanded group or verb, or a flag before the verb other than `-R` or
 * `--repo`. A help word is no exception, since rule 2 has none.
 */
function read(words: Word[], at: Place, env: Word[], host: boolean): Write[] {
  const g = words[1]
  const unknown = (label: string): Write[] => [{ ...at, action: 'api', label, next: '', unknown: true }]
  if (g === undefined) return unknown('gh')
  if (READ_GROUPS.has(g.text) || (g.text === '--version' && words.length === 2)) return []
  if (g.dynamic || g.text.startsWith('-')) return unknown('gh')
  if (!GROUPS.has(g.text) && g.text !== 'api') return unknown(`gh ${g.text}`)
  if (g.text === 'api') return gh(words, at, env, host, 'api')
  // gh reads -R and --repo of pr, issue and release before the verb too; they move after it.
  let i = 2
  const moved: Word[] = []
  while (words[i]?.text.startsWith('-')) {
    const t = words[i]?.text as string
    if ((t === '-R' || t === '--repo') && words[i + 1] !== undefined) {
      moved.push(words[i] as Word, words[i + 1] as Word)
      i += 2
    } else if (t.startsWith('--repo=')) moved.push(words[i++] as Word)
    else return unknown(`gh ${g.text}`)
  }
  const v = words[i]
  if (v === undefined) return unknown(`gh ${g.text}`)
  if (v.dynamic) return unknown(`gh ${g.text}`)
  const key = ALIASES[`${g.text} ${v.text}`] ?? `${g.text} ${v.text}`
  if (READS.has(key)) return []
  if (FLAGS[key] === undefined) return unknown(`gh ${key}`)
  const verb = key.slice(key.indexOf(' ') + 1)
  return gh([words[0] as Word, g, { ...v, text: verb, raw: verb }, ...moved, ...words.slice(i + 1)], at, env, host, key)
}

/**
 * The writes a gh command of `key` in FLAGS makes, its words put in gh's
 * order: none, one, or for issue edit one more for each relationship flag
 * that names an issue by something other than its number.
 */
function gh(words: Word[], at: Place, env: Word[], host: boolean, key: string): Write[] {
  const group = words[1]?.text
  const table = FLAGS[key] as { switches: string[]; valued: string[] }
  const switches = new Set(table.switches)
  const valued = new Set([...table.valued, ...(group === 'api' ? [] : ['-R', '--repo'])])
  let sure = !host
  const flags: [string, Word][] = []
  const positional: Word[] = []
  const TRUE: Word = { text: 'true', raw: 'true', dynamic: false }
  for (let i = group === 'api' ? 2 : 3; i < words.length; i++) {
    const w = words[i] as Word
    const t = w.text
    if (!whole(w)) sure = false
    if (t === '--') {
      sure = false
      positional.push(...words.slice(i + 1))
      break
    }
    if (!t.startsWith('-') || t === '-') positional.push(w)
    else if (t.startsWith('--') && t.includes('=')) {
      const name = t.slice(0, t.indexOf('='))
      if (!switches.has(name) && !valued.has(name)) sure = false
      flags.push([name, { text: t.slice(name.length + 1), raw: w.raw, dynamic: w.dynamic }])
    } else if (switches.has(t)) flags.push([t, TRUE])
    else if (valued.has(t)) {
      const value = words[++i]
      if (value === undefined) sure = false
      else {
        if (!whole(value)) sure = false
        flags.push([t, value])
      }
    } else if (!t.startsWith('--') && t.length > 2) {
      // A bundle of short flags, as gh's flag parser reads it: switches, then a valued flag taking the rest or the next word.
      for (let j = 1; j < t.length; j++) {
        const f = `-${t[j]}`
        if (switches.has(f)) {
          flags.push([f, TRUE])
          continue
        }
        if (!valued.has(f) || f === '-R') sure = false
        else if (j + 1 < t.length) flags.push([f, { text: t.slice(j + 1), raw: w.raw, dynamic: w.dynamic }])
        else {
          const value = words[++i]
          if (value === undefined || !whole(value)) sure = false
          if (value !== undefined) flags.push([f, value])
        }
        break
      }
    } else sure = false
  }
  const has = (...names: string[]) => flags.some(([name]) => names.includes(name))
  const values = (...names: string[]) => flags.filter(([name]) => names.includes(name)).map(([, w]) => w)
  const base = ghWrite(words, at)
  const write = (action: string, label: string | undefined, repo: string | undefined): Write => ({
    ...at,
    action: base?.action ?? action,
    ...((base?.label ?? label) === undefined ? {} : { label: base?.label ?? label }),
    next: base?.next ?? '',
    ...(base?.note === undefined ? {} : { note: base.note }),
    ...(sure && repo !== undefined ? { repo } : {}),
  })
  if (group === 'api') {
    const method = values('-X', '--method').pop()
    const fields = has('-f', '-F', '--field', '--raw-field', '--input')
    const endpoint = positional[0]
    if (positional.length > 1) sure = false
    const path = endpoint?.text.replace(/^\//, '')
    if (endpoint !== undefined && !endpoint.dynamic && path === 'graphql') return mutates(flags) ? [write('api', 'gh api graphql', undefined)] : []
    const verb = method === undefined ? '' : method.dynamic ? 'DYNAMIC' : method.text.toUpperCase()
    if (verb === 'GET' || verb === 'HEAD' || (verb === '' && !fields)) return []
    if (has('--hostname')) sure = false
    // A `.` or `..` segment or a `%` escape may lead the request out of the repository its first segments name.
    const climbs = /(^|\/)\.\.?(\/|$)|%/.test(path ?? '')
    const found = endpoint === undefined || endpoint.dynamic || climbs ? null : /^repos\/([^/]+)\/([^/]+)(?:\/|$)/.exec(path ?? '')
    const [owner, name] = [found?.[1], found?.[2]]
    // gh fills `{owner}/{repo}` from GH_REPO and ignores GH_REPO for a literal path, so a literal path with GH_REPO is two places.
    const repo =
      found === null ? undefined
      : owner === '{owner}' && name === '{repo}' ? (env.length === 1 ? plain(env[0]) : undefined)
      : env.length === 0 && PLAIN.test(`${owner}/${name}`) ? `${owner}/${name}`
      : undefined
    return [write('api', 'gh api', repo)]
  }
  const text = TEXT[key]
  const action = ACTIONS[key]
  // A command that writes only some content writes when any flag may carry text, or when the mod cannot read every flag.
  const quiet = new Set([...(NO_TEXT[key] ?? []), '-R', '--repo'])
  const content = (text !== undefined && has(...text)) || flags.some(([name]) => !quiet.has(name))
  if (action === undefined && !content) return sure ? [] : [write('api', `gh ${key}`, undefined)]
  const selector = positional[0]
  const url = (group === 'pr' || group === 'issue') && selector !== undefined && (selector.dynamic || selector.text.includes(':'))
  const sources: Word[] = [...values('-R', '--repo'), ...(url || (key === 'repo edit' && selector) ? [selector as Word] : []), ...env]
  const only = sources.length === 1 ? sources[0] : undefined
  const read = only === undefined ? undefined : only === selector && url ? (only.dynamic ? undefined : URL.exec(only.text)?.[1]) : plain(only)
  const repo = group === 'pr' || group === 'issue' ? many(positional, read) : read
  const label = action === undefined ? `gh ${key}` : undefined
  // A relationship flag names its issue by number in the same repository, or by URL in any repository, which is checked too.
  // gh splits its value at commas into several issues, so a value with a comma is not read.
  const linked = flags
    .filter(([name]) => RELATIONS.includes(name))
    .map(([, w]) => w)
    .filter(w => w.dynamic || !/^#?\d+$/.test(w.text))
    .map(w => write(action ?? 'api', label, w.dynamic || w.text.includes(',') ? undefined : URL.exec(w.text)?.[1]))
  return [write(action ?? 'api', label, repo), ...linked]
}

/**
 * The repository a pr or issue command names, given its `positional` words
 * and the repository `read` from its first word, -R or GH_REPO. gh takes
 * several issues and uses the repository of a URL among them in place of
 * -R, so with more than one word the repository is read only when every word
 * is a number, or every word is a URL of one repository that `read` names
 * from the first.
 */
function many(positional: Word[], read: string | undefined): string | undefined {
  if (positional.length < 2) return read
  if (positional.every(w => !w.dynamic && /^#?\d+$/.test(w.text))) return read
  const repos = new Set(positional.map(w => (w.dynamic ? undefined : URL.exec(w.text)?.[1])))
  return repos.size === 1 && repos.has(read) ? read : undefined
}

/**
 * Whether a graphql call's query may hold a mutation, which names its
 * repository by node id: a field that says `mutation` in any case, a field
 * read from a file with `@`, `--input`, or a field the shell expands.
 */
function mutates(flags: [string, Word][]): boolean {
  return flags.some(
    ([name, w]) =>
      name === '--input' ||
      (['-f', '-F', '--field', '--raw-field'].includes(name) &&
        (w.dynamic || /mutation/i.test(w.text) || ((name === '-F' || name === '--field') && /^[^=]*=@/.test(w.text)))),
  )
}
