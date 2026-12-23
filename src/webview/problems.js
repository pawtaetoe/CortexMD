// Words for a failed call from the link's view, in plain terms and saying what to do.
const WORDS = {
  NOT_FOUND: 'That page isn’t here anymore. It may have been moved or deleted.',
  PATH_INVALID: 'That name can’t be used. Try a different one.',
  ALREADY_EXISTS: 'A page with that name is already there. Choose a different name.',
  AMBIGUOUS_QUOTE:
    'Select a passage that appears only once on the page, within one paragraph, then try again.',
  TOO_LARGE: 'That file is over the 100 MB limit. Choose a smaller file.',
}

// Refusals the server sends as PATH_INVALID, by the end of their message.
const MEMBER_KEYS = "only its owner can change a page's id or write policy"
const SPLITS_LINK = 'a comment there would break a link'
const HIDES_COMMENTS = "the page's text would take in its comments"

const COMMENT_REFUSALS = {
  [MEMBER_KEYS]:
    'Nothing was changed, because the lines at the top of this page would then change its “id” or “write_policy”, and only its owner can do that. Ask the owner to check those lines.',
  [SPLITS_LINK]:
    'That passage cuts a link in two, so a comment can’t go there. Select words outside the link, then choose Comment again. What you typed stays here.',
}

const SAVE_REFUSALS = {
  [MEMBER_KEYS]:
    'Only the page’s owner can change its “id” or “write_policy”. Find the lines near the top of the page that start with those words. Remove any you added, and put the others back as they were.',
  [HIDES_COMMENTS]:
    'The “---” line at the top of the page would hide its comments. Remove that line, or put some text above it.',
}

function refusalIn(words, error) {
  if (error?.code !== 'PATH_INVALID') return null
  const reason = Object.keys(words).find((each) => error.serverMessage?.endsWith(each))
  return words[reason] ?? null
}

// Why the server won't store the page as typed and what to change, when a retry can't work.
export const saveRefusal = (error) => refusalIn(SAVE_REFUSALS, error)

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
