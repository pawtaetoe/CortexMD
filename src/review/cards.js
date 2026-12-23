// 'suggestion' for a card proposing a change, else 'comment'.
export const cardKind = (card) => (card.suggestion ? 'suggestion' : 'comment')

// Each kind's icon and words, so colour is never the only cue (docs/03 §4 item 8).
export const REVIEW_KINDS = {
  comment: { icon: '💬', label: 'Comment' },
  suggestion: { icon: '✎', label: 'Suggested change' },
}
