// The licences of the fonts, icons and packages the app is built with, from Flutter's registry:
// a list by name, each opening its own text.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../kit/app_icons.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import '../layout.dart';

// Each name's licences, in the alphabet's order.
typedef _Licences = List<({String name, List<LicenseEntry> entries})>;

Future<void> showLicences(BuildContext context) =>
    showPanel<void>(context, (context) => const _LicenceList());

Future<_Licences> _read() async {
  final byName = <String, List<LicenseEntry>>{};
  await for (final entry in LicenseRegistry.licenses) {
    for (final name in entry.packages) {
      (byName[name] ??= []).add(entry);
    }
  }
  return [for (final MapEntry(:key, :value) in byName.entries) (name: key, entries: value)]
    ..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
}

class _LicenceList extends StatefulWidget {
  const _LicenceList();

  @override
  State<_LicenceList> createState() => _LicenceListState();
}

class _LicenceListState extends State<_LicenceList> {
  final _licences = _read();

  @override
  Widget build(BuildContext context) => _LicencePanel(
    title: 'Licences',
    child: FutureBuilder<_Licences>(
      future: _licences,
      builder: (context, read) {
        final palette = Palette.of(context);
        if (read.hasError) {
          return Text(
            'Couldn’t read the licences.',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          );
        }
        final licences = read.data;
        if (licences == null) return const Skeleton(label: 'Reading licences');
        return ListView.builder(
          itemCount: licences.length,
          itemBuilder: (context, at) {
            final (:name, :entries) = licences[at];
            return Pressable(
              onPressed: () => showPanel<void>(
                context,
                (context) => _LicenceText(name: name, entries: entries),
                dims: false,
              ),
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: minHit(context) - 2 * Space.tight),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        name,
                        style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
                      ),
                    ),
                    const SizedBox(width: Space.sm),
                    Icon(AppIcons.openRow, size: 16, color: palette.muted),
                  ],
                ),
              ),
            );
          },
        );
      },
    ),
  );
}

class _LicenceText extends StatelessWidget {
  const _LicenceText({required this.name, required this.entries});

  final String name;
  final List<LicenseEntry> entries;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final paragraphs = [
      for (final (at, entry) in entries.indexed) ...[if (at > 0) null, ...entry.paragraphs],
    ];
    return _LicencePanel(
      title: name,
      child: SelectionArea(
        child: ListView.builder(
          itemCount: paragraphs.length,
          itemBuilder: (context, at) {
            final paragraph = paragraphs[at];
            if (paragraph == null) return Divider(height: Space.xl, color: palette.border);
            final centred = paragraph.indent == LicenseParagraph.centeredIndent;
            return Padding(
              padding: EdgeInsets.only(
                left: centred ? 0 : paragraph.indent * Space.lg,
                bottom: Space.sm,
              ),
              child: Text(
                paragraph.text,
                textAlign: centred ? TextAlign.center : null,
                style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text),
              ),
            );
          },
        ),
      ),
    );
  }
}

// A heading over a list that fills the panel; Escape closes it.
class _LicencePanel extends StatelessWidget {
  const _LicencePanel({required this.title, required this.child});

  final String title;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    void close() => Navigator.of(context).pop();
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): close},
      child: PanelCard(
        label: title,
        width: 560,
        scrolls: false,
        child: FocusScope(
          autofocus: true,
          child: Padding(
            padding: const EdgeInsets.all(Space.xl),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                PanelHeading(title, onClose: close),
                const SizedBox(height: Space.md),
                Expanded(child: child),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
