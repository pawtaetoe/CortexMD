// Review cards in the order their passages appear (`order`, comment ids); comments whose
// passage is gone (edited away) follow, in the review block's order.
export function orderCards(cards, order) {
  const place = (card) => {
    const at = order.indexOf(card.id)
    return at === -1 ? order.length : at
  }
  return cards
    .map((card, index) => ({ card, index }))
    .sort((a, b) => place(a.card) - place(b.card) || a.index - b.index)
    .map(({ card }) => card)
}

// 'suggestion' for a card proposing a change, else 'comment'.
export const cardKind = (card) => (card.suggestion ? 'suggestion' : 'comment')

// Each kind's icon and words, so colour is never the only cue (docs/03 §4 item 8).
export const REVIEW_KINDS = {
  comment: { icon: '💬', label: 'Comment' },
  suggestion: { icon: '✎', label: 'Suggested change' },
}
