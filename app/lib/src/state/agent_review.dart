// Asking an agent for a review (docs/02 §1, docs/03 §4 item 1): agents run outside the app, so
// the request is a prompt copied for the user's agent, which reads the page itself for its
// rev_hash. The page menu and the palette offer the same two modes.
import 'page_paths.dart';

enum ReviewMode {
  commentOnly(
    value: 'comment_only',
    label: 'Comments only',
    hint: 'Copy a prompt asking your agent to comment on this page',
    keywords: ['review', 'agent', 'comment', 'feedback', 'ai'],
    step:
        'Comment only: point out problems and ask questions, without rewriting anything. '
        'Leave out `suggestion`.',
  ),
  suggest(
    value: 'suggest',
    label: 'Comments and changes',
    hint: 'Copy a prompt asking your agent to comment and propose changes',
    keywords: ['review', 'agent', 'suggest', 'changes', 'edit', 'feedback', 'ai'],
    step:
        'Comment, and where a passage should change, give its replacement text as '
        '`suggestion` (one line).',
  );

  const ReviewMode({
    required this.value,
    required this.label,
    required this.hint,
    required this.keywords,
    required this.step,
  });

  // What `review_mode` holds, and the prompt names.
  final String value;
  final String label;
  final String hint;
  // What the palette finds it by.
  final List<String> keywords;
  // What the prompt asks the agent to write.
  final String step;
}

// The page's path as an agent's tools name it (docs/02 §6, docs/06 §4): Server pages as they
// are, space pages under `@<slug>/`, pages shared with the user under `@shared/<slug>/`, and
// Local ones under `@local/` while the Server side shows too.
String agentPath(String path, {required bool serverShown}) {
  final side = sideOf(path);
  final plain = plainPath(path);
  return switch (side) {
    'server' => plain,
    'local' => serverShown ? '@local/$plain' : plain,
    _ when side.startsWith('space:') => '@${_slugOf(side)}/$plain',
    _ => '@shared/${_slugOf(side)}/$plain',
  };
}

String _slugOf(String side) => side.substring(side.indexOf(':') + 1);

// The prompt asking for a review of the page at `path` titled `title`.
String reviewPrompt({
  required String path,
  required String title,
  required ReviewMode mode,
  required bool serverShown,
}) {
  final page = agentPath(path, serverShown: serverShown);
  return [
    'Please review the CortexMD page “$title” ($page) with the kb_review_note tool, '
        'mode ${mode.value}.',
    '1. Read it with kb_read for its text and rev_hash.',
    '2. ${mode.step}',
    '3. Quote each passage exactly from one line of the text, with a few more words if it '
        'repeats.',
    '4. Send every annotation in one kb_review_note call with that rev_hash. Change the page '
        'no other way.',
  ].join('\n');
}
