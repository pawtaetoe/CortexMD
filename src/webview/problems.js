// Words for a failed call from the link's view, in plain terms and saying what to do.
const WORDS = {
  NOT_FOUND: 'That page isn’t here anymore. It may have been moved or deleted.',
  PATH_INVALID: 'That name can’t be used. Try a different one.',
  ALREADY_EXISTS: 'A page with that name is already there. Choose a different name.',
  AMBIGUOUS_QUOTE:
    'Select a passage that appears only once on the page, within one paragraph, then try again.',
  TOO_LARGE: 'That file is over the 100 MB limit. Choose a smaller file.',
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
  return WORDS[error?.code] ?? error?.problem ?? 'Something went wrong. Try again.'
}
