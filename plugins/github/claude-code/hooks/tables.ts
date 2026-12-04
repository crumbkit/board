// The commands of gh 2.103.0 that named.ts reads in a checkout a boundary
// covers: their flags, which of them carry no free text, their board
// actions and aliases, and the commands that only read.

/**
 * The flags gh 2.103.0 lists for each command the mod reads, apart from
 * `--help` and `-R`/`--repo`: switches take no value and valued flags take
 * the next word. A flag in neither list, `--help` included, makes the
 * repository unread.
 */
export const FLAGS: Record<string, { switches: string[]; valued: string[] }> = {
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
export const NO_TEXT: Record<string, string[]> = {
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
export const ACTIONS: Record<string, string> = {
  'pr create': 'pr-create',
  'pr edit': 'pr-edit',
  'pr comment': 'comment',
  'issue comment': 'comment',
  'issue create': 'issue-create',
  'release create': 'release-create',
}

/** gh's aliases of the commands it reads, as gh 2.103.0 lists them. */
export const ALIASES: Record<string, string> = {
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
export const READS = new Set([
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
export const READ_GROUPS = new Set(['version', 'status', 'browse', 'completion', 'search', 'licenses'])

/**
 * gh 2.103.0's built-in command groups. With the leaf commands api and copilot and READ_GROUPS, they are
 * gh's built-in top-level commands; any other first word is a user alias or
 * an extension, which gh expands into a command the mod cannot see.
 */
export const GROUPS = new Set([
  'agent-task', 'alias', 'attestation', 'auth', 'cache', 'codespace', 'config', 'discussion', 'extension', 'gist', 'gpg-key',
  'issue', 'label', 'org', 'pr', 'preview', 'project', 'release', 'repo', 'ruleset', 'run', 'secret', 'skill', 'ssh-key',
  'variable', 'workflow',
])
