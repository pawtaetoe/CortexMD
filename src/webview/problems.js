// Words for a failed call from the link's view, in plain terms and saying what to do.
const WORDS = {
  NOT_FOUND: 'That page isn’t here anymore. It may have been moved or deleted.',
  PATH_INVALID: 'That name can’t be used. Try a different one.',
  ALREADY_EXISTS: 'A page with that name is already there. Choose a different name.',
  AMBIGUOUS_QUOTE:
    'A comment can’t go on that passage. Select words within one paragraph, outside links and code and all in one style, then try again.',
  TOO_LARGE: 'That file is over the 100 MB limit. Choose a smaller file.',
}

// Refusals the server sends as PATH_INVALID, by the end of their message.
const MEMBER_KEYS = "only its owner can change a page's id or write policy"
const SPLITS_LINK = 'a comment there would break a link'
const HIDES_COMMENTS = "the page's text would take in its comments"
const LOSES_LINK = "a link to a page its owner hasn't shared would stop being a link there"

const COMMENT_REFUSALS = {
  [MEMBER_KEYS]:
    'Nothing was changed, because the lines at the top of this page would then change its “id” or “write_policy”, and only its owner can do that. Ask the owner to check those lines.',
  [SPLITS_LINK]:
    'That passage cuts a link in two, so a comment can’t go there. Select words outside the link, then choose Comment again. What you typed stays here.',
  [LOSES_LINK]:
    'Nothing was changed, because a link next to that passage would then stop working. Select a passage further from the link, then try again. What you typed stays here.',
}

const SAVE_REFUSALS = {
  [MEMBER_KEYS]:
    'Only the page’s owner can change its “id” or “write_policy”. Find the lines near the top of the page that start with those words. Remove any you added, and put the others back as they were.',
  [HIDES_COMMENTS]:
    'The “---” line at the top of the page would hide its comments. Remove that line, or put some text above it.',
  [LOSES_LINK]:
    'A link on this page would stop working where you put it. Leave a space between it and any web address, and keep it out of code, formulas and footnotes. If it still can’t be saved, undo your last change near the link.',
}

function refusalIn(words, error) {
  if (error?.code !== 'PATH_INVALID') return null
  const reason = Object.keys(words).find((each) => error.serverMessage?.endsWith(each))
  return words[reason] ?? null
}

const TOO_LARGE_TO_SAVE =
  'This page is too large to save here. Shorten it, and copy any text you want to keep before you leave the page.'

// The end of the server's message when the page is not too large, but took it too long.
const TOO_SLOW = 'took too long to check for a guest to save; its owner can'
const TOO_SLOW_TO_SAVE =
  'The server took too long to check this page. Shorten it, or undo your last change, and copy any text you want to keep before you leave the page.'

// Why the server won't store the page as typed and what to change, when a retry can't work.
// The size limit answers with its status alone, before the server reads the page.
export function saveRefusal(error) {
  if (error?.status !== 413) return refusalIn(SAVE_REFUSALS, error)
  return error.serverMessage?.endsWith(TOO_SLOW) ? TOO_SLOW_TO_SAVE : TOO_LARGE_TO_SAVE
}

export function problemText(error) {
  if (error instanceof TypeError) {
    return 'Couldn’t reach the server. Check your connection, then try again.'
  }
  if (error?.code === 'POLICY_DENIED') {
    return error.serverMessage ?? 'This link can’t make that change.'
  }
  // A server from before comments had ids, which can't delete by one.
  if (error?.code === 'PATH_INVALID' && error.serverMessage === 'comment is missing') {
    return 'Nothing was deleted, because this page and the server are different versions. Refresh the page, then try again.'
  }
  const refusal = refusalIn(COMMENT_REFUSALS, error)
  return refusal ?? WORDS[error?.code] ?? error?.problem ?? 'Something went wrong. Try again.'
}
