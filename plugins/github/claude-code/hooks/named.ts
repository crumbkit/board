import { TEXT, WRAPPERS, ghWrite, move, segments } from './command'
import type { Place, Word, Write } from './command'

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
 * the next word. A flag in neither list makes the repository unread.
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

/** The board action of each gh command that always writes. */
const ACTIONS: Record<string, string> = {
  'pr create': 'pr-create',
  'pr edit': 'pr-edit',
  'pr comment': 'comment',
  'issue comment': 'comment',
  'issue create': 'issue-create',
  'release create': 'release-create',
}

/** A plain owner/name, the shape of board_plugin::shape::Repository. */
const PLAIN = /^[A-Za-z0-9-]+\/[A-Za-z0-9._-]+$/

/** A pull request or issue URL: https on github.com, with no userinfo, port or `www.`, and any path after the number. */
const URL = /^https:\/\/github\.com\/([A-Za-z0-9-]+\/[A-Za-z0-9._-]+)\/(?:pull|issues)\/\d+(?:[/?#].*)?$/

/** Whether the shell passes `w` as one word: it is literal, or one double-quoted string. */
const whole = (w: Word) => !w.dynamic || /^"(?:[^"\\]|\\.)*"$/s.test(w.raw)

/** The plain owner/name a literal word holds, or undefined. */
const plain = (w: Word | undefined) => (w !== undefined && !w.dynamic && PLAIN.test(w.text) ? w.text : undefined)

/** Each gh write in `source` in order, with `repo` only when the mod reads the one repository it names. Null when it does not parse. */
export function named(source: string): Write[] | null {
  if (!/\bgh\b/.test(source)) return []
  const all = segments(source)
  if (all === null) return null
  const found: Write[] = []
  let cd: Place = { cd: '', dir: '' }
  const outer: Place[] = []
  for (const segment of all) {
    const bound = segment.length === 1 ? segment[0]?.raw : undefined
    if (bound === '(' || bound === ')') {
      cd = bound === '(' ? (outer.push(cd), cd) : (outer.pop() ?? cd)
      continue
    }
    let words = segment
    // GH_REPO and GH_HOST count only as assignments before gh, as the shell passes them to it.
    const env: Word[] = []
    let host = false
    while (words[0] !== undefined && (WRAPPERS.has(words[0].text) || /^[A-Za-z_]\w*=/.test(words[0].text))) {
      const first = words[0]
      if (first.text.startsWith('GH_REPO=')) env.push({ ...first, text: first.text.slice(8) })
      if (first.text.startsWith('GH_HOST=')) host = true
      words = words.slice(1)
    }
    const head = words[0]
    if (head === undefined || head.dynamic) continue
    if (head.text === 'cd') cd = move(cd, words[1])
    if (head.text !== 'gh') continue
    const write = read(words, cd, env, host)
    if (write !== null) found.push(write)
  }
  return found
}

/** The write gh `words` make, with the repository they name when the mod reads exactly one, or null for no write. */
function read(words: Word[], at: Place, env: Word[], host: boolean): Write | null {
  const [group, verb] = [words[1]?.text, words[2]?.text]
  const key = group === 'api' ? 'api' : `${group} ${verb}`
  const table = FLAGS[key]
  if (table === undefined) return null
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
    } else if (!t.startsWith('--') && t.length > 2 && valued.has(t.slice(0, 2)) && t.slice(0, 2) !== '-R') {
      flags.push([t.slice(0, 2), { text: t.slice(2), raw: w.raw, dynamic: w.dynamic }])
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
    if (endpoint !== undefined && !endpoint.dynamic && path === 'graphql') return mutates(flags) ? write('api', 'gh api graphql', undefined) : null
    const verb = method === undefined ? '' : method.dynamic ? 'DYNAMIC' : method.text.toUpperCase()
    if (verb === 'GET' || verb === 'HEAD' || (verb === '' && !fields)) return null
    if (has('--hostname')) sure = false
    const found = endpoint === undefined || endpoint.dynamic ? null : /^repos\/([^/]+)\/([^/]+)(?:\/|$)/.exec(path ?? '')
    const [owner, name] = [found?.[1], found?.[2]]
    // gh fills `{owner}/{repo}` from GH_REPO and ignores GH_REPO for a literal path, so a literal path with GH_REPO is two places.
    const repo =
      found === null ? undefined
      : owner === '{owner}' && name === '{repo}' ? (env.length === 1 ? plain(env[0]) : undefined)
      : env.length === 0 && PLAIN.test(`${owner}/${name}`) ? `${owner}/${name}`
      : undefined
    return write('api', 'gh api', repo)
  }
  const text = TEXT[key]
  const action = ACTIONS[key]
  if (action === undefined && !(text !== undefined && has(...text))) return null
  const selector = positional[0]
  const url = (group === 'pr' || group === 'issue') && selector !== undefined && (selector.dynamic || selector.text.includes(':'))
  const sources: Word[] = [...values('-R', '--repo'), ...(url || (key === 'repo edit' && selector) ? [selector as Word] : []), ...env]
  const only = sources.length === 1 ? sources[0] : undefined
  const repo = only === undefined ? undefined : only === selector && url ? (only.dynamic ? undefined : URL.exec(only.text)?.[1]) : plain(only)
  return write(action ?? 'api', action === undefined ? `gh ${key}` : undefined, repo)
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
