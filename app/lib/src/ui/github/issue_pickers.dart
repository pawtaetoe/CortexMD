// The issue screen's Labels and Assigned to: a row showing the current choice, and the
// multi-select panels behind it. Labels come from the repository's mirrored labels; assignees
// are Peers with a GitHub username first, then logins already seen on the repository, then a
// typed username.
import 'package:flutter/material.dart';

import '../../rust/api/github.dart';
import '../../rust/api/people.dart';
import '../kit/app_progress.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'issue_parts.dart';
import 'pick_row.dart';

// A field of the issue by name, its value, and a tap to change it.
class IssueFieldRow extends StatelessWidget {
  const IssueFieldRow({
    super.key,
    required this.name,
    required this.spoken,
    required this.editable,
    required this.onPressed,
    required this.child,
  });

  final String name;
  // What screen readers say for the value, as `child` may be pills.
  final String spoken;
  // Whether the repository takes writes; if not the value shows as it is, with no change on offer.
  final bool editable;
  final VoidCallback onPressed;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Text(
          '$name: ',
          style: TextStyle(fontSize: Font.ui, color: palette.muted),
        ),
        Flexible(
          child: Pressable(
            label: editable ? '$name: $spoken. Change' : '$name: $spoken',
            onPressed: editable ? onPressed : null,
            child: ExcludeSemantics(
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Flexible(child: child),
                  if (editable) ...[
                    const SizedBox(width: Space.xs),
                    Icon(Icons.edit_outlined, size: 14, color: palette.faint),
                  ],
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

// Picks the issue's labels; the whole list as chosen, or null when closed without saving.
Future<List<String>?> pickLabels(
  BuildContext context, {
  required Future<List<IssueLabel>> Function() labels,
  required List<String> current,
}) => showPanel<List<String>>(context, (_) => _LabelPicker(labels: labels, current: current));

class _LabelPicker extends StatefulWidget {
  const _LabelPicker({required this.labels, required this.current});

  final Future<List<IssueLabel>> Function() labels;
  final List<String> current;

  @override
  State<_LabelPicker> createState() => _LabelPickerState();
}

class _LabelPickerState extends State<_LabelPicker> {
  late final Future<List<IssueLabel>?> _labels = widget.labels().then<List<IssueLabel>?>(
    (labels) => labels,
    onError: (Object _) => null,
  );
  late final _picked = {...widget.current};

  // The repository's labels, then any the issue has that the mirror doesn't list.
  List<IssueLabel> _choices(List<IssueLabel> known) => [
    ...known,
    for (final name in widget.current)
      if (!known.any((label) => label.name == name)) IssueLabel(name: name, color: ''),
  ];

  @override
  Widget build(BuildContext context) {
    return PanelCard(
      label: 'Labels',
      width: 420,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Labels', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            FutureBuilder<List<IssueLabel>?>(
              future: _labels,
              builder: (context, snapshot) {
                if (snapshot.connectionState != ConnectionState.done) {
                  return const _Loading('Loading labels');
                }
                final known = snapshot.data;
                final choices = _choices(known ?? const []);
                return Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (known == null)
                      _Note(
                        'Couldn’t read this repository’s labels. Refresh from GitHub and try again.',
                      )
                    else if (choices.isEmpty)
                      _Note('This repository has no labels yet. Add them on GitHub.'),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxHeight: 320),
                      child: ListView(
                        shrinkWrap: true,
                        children: [
                          for (final label in choices)
                            PickRow(
                              label: label.name,
                              picked: _picked.contains(label.name),
                              onToggle: () => setState(
                                () => _picked.contains(label.name)
                                    ? _picked.remove(label.name)
                                    : _picked.add(label.name),
                              ),
                              child: Row(
                                children: [
                                  _Swatch(label.color),
                                  const SizedBox(width: Space.sm),
                                  Flexible(child: LabelPill(label.name)),
                                ],
                              ),
                            ),
                        ],
                      ),
                    ),
                  ],
                );
              },
            ),
            const SizedBox(height: Space.xl),
            PanelFooter(
              action: 'Save',
              onAction: () => Navigator.of(context).pop(_picked.toList()),
            ),
          ],
        ),
      ),
    );
  }
}

// A label's colour as a small dot; nothing for one the mirror holds no colour for.
class _Swatch extends StatelessWidget {
  const _Swatch(this.hex);

  final String hex;

  @override
  Widget build(BuildContext context) {
    final value = int.tryParse(hex, radix: 16);
    return Container(
      width: 12,
      height: 12,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        color: value == null ? null : Color(0xFF000000 | value),
        border: Border.all(color: Palette.of(context).border),
      ),
    );
  }
}

class _Note extends StatelessWidget {
  const _Note(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.sm),
    child: Text(
      words,
      style: TextStyle(fontSize: Font.ui, height: 1.5, color: Palette.of(context).muted),
    ),
  );
}

// A spinner in the space of two rows, so the card keeps its height while choices load.
class _Loading extends StatelessWidget {
  const _Loading(this.label);

  final String label;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: 2 * 44,
    child: Align(
      alignment: Alignment.centerLeft,
      child: AppProgress.spinner(label: label),
    ),
  );
}

// GitHub usernames: letters, digits and single hyphens inside, up to 39.
final _login = RegExp(r'^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$');

// `@Ada ` as `Ada`; null when it isn't a username.
String? loginFrom(String text) {
  final login = text.trim().replaceFirst(RegExp('^@'), '');
  return _login.hasMatch(login) ? login : null;
}

// Picks the issue's assignees; the whole list as chosen, or null when closed without saving.
Future<List<String>?> pickAssignees(
  BuildContext context, {
  required Future<List<Peer>> Function() peers,
  required Future<List<String>> Function() seen,
  required List<String> current,
}) => showPanel<List<String>>(
  context,
  (_) => _AssigneePicker(peers: peers, seen: seen, current: current),
);

class _AssigneePicker extends StatefulWidget {
  const _AssigneePicker({required this.peers, required this.seen, required this.current});

  final Future<List<Peer>> Function() peers;
  final Future<List<String>> Function() seen;
  final List<String> current;

  @override
  State<_AssigneePicker> createState() => _AssigneePickerState();
}

class _AssigneePickerState extends State<_AssigneePicker> {
  // Peers with a login, and logins seen on the repository; either left empty when it can't be
  // read, and `_unread` set so the picker says so rather than look like nobody to assign.
  late final _loaded = Future.wait<Object>([
    widget.peers().then<Object>((peers) => peers, onError: (Object _) => _missing(<Peer>[])),
    widget.seen().then<Object>((seen) => seen, onError: (Object _) => _missing(<String>[])),
  ]);
  var _unread = false;
  final _typed = TextEditingController();
  // Logins by their lower case, as GitHub ignores case; each keeps the spelling it came with.
  late final _picked = {for (final login in widget.current) login.toLowerCase(): login};
  // Logins typed in, shown with the seen ones.
  final _added = <String>[];
  String? _failure;

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  Object _missing(Object empty) {
    _unread = true;
    return empty;
  }

  bool _has(String login) => _picked.containsKey(login.toLowerCase());

  void _toggle(String login) => setState(() {
    if (_has(login)) {
      _picked.remove(login.toLowerCase());
    } else {
      _picked[login.toLowerCase()] = login;
    }
  });

  // Takes the typed username into the list, picked. False when it isn't one.
  bool _take() {
    final text = _typed.text.trim();
    if (text.isEmpty) return true;
    final login = loginFrom(text);
    if (login == null) {
      setState(
        () => _failure =
            'That doesn’t look like a GitHub username. Use letters, numbers and hyphens.',
      );
      return false;
    }
    setState(() {
      _failure = null;
      if (!_has(login)) {
        _picked[login.toLowerCase()] = login;
        _added.add(login);
      }
      _typed.clear();
    });
    return true;
  }

  void _save() {
    if (_take()) Navigator.of(context).pop(_picked.values.toList());
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: 'Assigned to',
      width: 420,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Assigned to', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            FutureBuilder<List<Object>>(
              future: _loaded,
              builder: (context, snapshot) {
                final loaded = snapshot.data;
                if (loaded == null) return const _Loading('Loading people');
                final peers = [
                  for (final peer in loaded[0] as List<Peer>)
                    if (peer.githubLogin != null) peer,
                ];
                final known = {for (final peer in peers) peer.githubLogin!.toLowerCase()};
                // Seen on the repository, then those assigned now or typed in, each once.
                final others = <String>[];
                for (final login in [...loaded[1] as List<String>, ...widget.current, ..._added]) {
                  final key = login.toLowerCase();
                  if (!known.contains(key) && !others.any((each) => each.toLowerCase() == key)) {
                    others.add(login);
                  }
                }
                return Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (_unread)
                      _Note(
                        'Couldn’t read the people on this repository. '
                        'You can still type a GitHub username below.',
                      ),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxHeight: 320),
                      child: ListView(
                        shrinkWrap: true,
                        children: [
                          if (peers.isNotEmpty) ...[
                            _Heading('People you work with'),
                            for (final peer in peers)
                              PickRow(
                                label: '${peer.name}, @${peer.githubLogin}',
                                picked: _has(peer.githubLogin!),
                                onToggle: () => _toggle(peer.githubLogin!),
                                child: Row(
                                  children: [
                                    Flexible(
                                      child: Text(
                                        peer.name,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: TextStyle(fontSize: Font.ui, color: palette.text),
                                      ),
                                    ),
                                    const SizedBox(width: Space.sm),
                                    Text(
                                      '@${peer.githubLogin}',
                                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                                    ),
                                  ],
                                ),
                              ),
                          ],
                          if (others.isNotEmpty) ...[
                            _Heading(
                              peers.isEmpty ? 'On this repository' : 'Others on this repository',
                            ),
                            for (final login in others)
                              PickRow(
                                label: '@$login',
                                picked: _has(login),
                                onToggle: () => _toggle(login),
                                child: Text(
                                  '@$login',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                                ),
                              ),
                          ],
                        ],
                      ),
                    ),
                  ],
                );
              },
            ),
            const SizedBox(height: Space.md),
            SettingsField(
              controller: _typed,
              label: 'Or type a GitHub username',
              hint: 'username',
              onSubmitted: (_) => _take(),
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            PanelFooter(action: 'Save', onAction: _save),
          ],
        ),
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.sm, Space.sm, Space.sm, Space.xs),
    child: Semantics(
      header: true,
      child: Text(
        words,
        style: TextStyle(
          fontSize: Font.small,
          fontWeight: FontWeight.w500,
          color: Palette.of(context).muted,
        ),
      ),
    ),
  );
}
