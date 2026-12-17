// Each pair is a directory and the one word that sh, bash, zsh and fish read
// back as it. Board's Rust tests read the array between the brackets below as
// JSON, check each pair against Board's own quoting and read each word back
// through the four shells, so keep it JSON.
export const quoted: [string, string][] = [
  ["/work/a", "/work/a"],
  ["/work/Jane's notes", "'/work/Jane'\\''s notes'"],
  ["/work/a b", "'/work/a b'"],
  ["=work", "'=work'"],
  ["%work", "'%work'"],
  ["-x", "-x"],
  ["", "''"],
  ["/work/$HOME/*", "'/work/$HOME/*'"],
  ["/work/café", "'/work/café'"],
  ["C:\\books", "'C:'\\\\'books'"]
]
