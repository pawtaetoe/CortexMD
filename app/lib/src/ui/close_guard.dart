// Before the app closes or restarts: saves what was typed, and asks when some of it can't be.
import 'package:flutter/widgets.dart';

import '../state/unsaved_text.dart';
import '../state/workspace.dart';
import 'confirm.dart';
import 'left_edits.dart';

// How long the saves may take before it asks, so a folder that doesn't answer can't keep the
// window open.
const _saveTime = Duration(seconds: 3);

// Whether the app may close: all is saved, or the user chose to close without it.
Future<bool> mayClose(BuildContext context, Workspace workspace) async {
  // The focus stays during this one, so letters still on their way to the editor arrive.
  final answers = await _saves(workspace);
  final typingIn = FocusManager.instance.primaryFocus;
  // A field takes what was typed in it as it loses the focus, a microtask later.
  typingIn?.unfocus();
  await null;
  if (answers) await _saves(workspace);
  final pages = workspace.pages.unsaved.now;
  final reviews = await workspace.keepReviews().timeout(_saveTime, onTimeout: () => const []);
  if (pages.isEmpty && reviews.isEmpty) return true;
  if (!context.mounted) return false;
  final unsaved = [
    if (pages.isNotEmpty) _unsaved(workspace, pages),
    if (reviews.isNotEmpty)
      'Your unsent review of ${listedNames(reviews)} couldn’t be kept on this device.',
  ];
  final close = await confirm(
    context,
    title: 'Close without saving?',
    body: '${unsaved.join(' ')} If you close CortexMD now, what you typed there is lost.',
    action: 'Close anyway',
  );
  if (!close && (typingIn?.context?.mounted ?? false)) typingIn!.requestFocus();
  return close;
}

// Tries to save every page; false when that takes too long.
Future<bool> _saves(Workspace workspace) =>
    workspace.pages.saveAll().then((_) => true).timeout(_saveTime, onTimeout: () => false);

String _unsaved(Workspace workspace, List<NotSaved> pages) {
  final names = [for (final page in pages) '“${workspace.unsavedName(page.path, page.title)}”'];
  if (names.length > 1) return '${names.length} pages aren’t saved: ${listedNames(names)}.';
  final words = pages.single.words;
  return words == null ? '${names.single} isn’t saved yet.' : '${names.single} isn’t saved: $words';
}
