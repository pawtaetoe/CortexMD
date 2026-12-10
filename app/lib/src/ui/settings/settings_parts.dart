// The pieces Settings' sections share: a section with its heading and note, a labelled row,
// a text field, a line saying what failed, and a mixin reading what a section shows.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../buttons.dart';
import '../layout.dart';
import '../tokens.dart';

class SettingsSection extends StatelessWidget {
  const SettingsSection({super.key, required this.title, this.note, required this.children});

  final String title;
  // What the section is for, under its heading.
  final String? note;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: Space.xl),
      padding: const EdgeInsets.only(top: Space.lg),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: palette.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            header: true,
            child: Text(
              title,
              style: TextStyle(
                fontSize: Font.body + 1,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
          ),
          if (note != null) ...[
            const SizedBox(height: Space.xs),
            Text(
              note!,
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
          ],
          const SizedBox(height: Space.md),
          ...children,
        ],
      ),
    );
  }
}

// A setting's name on the left and its control on the right.
class SettingsRow extends StatelessWidget {
  const SettingsRow({super.key, required this.label, required this.child, this.detail});

  final String label;
  final String? detail;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: TextStyle(fontSize: Font.ui, color: palette.text),
        ),
        if (detail != null)
          Text(
            detail!,
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
      ],
    );
    // A phone stacks the control under its words, so the explanation keeps the full width.
    if (isPhone(context)) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.sm),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            words,
            const SizedBox(height: Space.sm),
            Align(alignment: Alignment.centerLeft, child: child),
          ],
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      child: Row(
        children: [
          Expanded(child: words),
          const SizedBox(width: Space.md),
          child,
        ],
      ),
    );
  }
}

class SettingsField extends StatelessWidget {
  const SettingsField({
    super.key,
    required this.controller,
    required this.label,
    this.hint,
    this.onSubmitted,
    this.monospace = false,
    this.autofocus = false,
    this.obscure = false,
    this.maxLength,
    this.focusNode,
    this.keyboardType,
    this.autofillHints,
  });

  final TextEditingController controller;
  final FocusNode? focusNode;
  // Stops typing past this many characters.
  final int? maxLength;
  final bool autofocus;
  // Hides what's typed, for passwords.
  final bool obscure;
  // Named above the field and to screen readers.
  final String label;
  final String? hint;
  final ValueChanged<String>? onSubmitted;
  final bool monospace;
  // The keyboard a phone opens for the field, such as one with @ for email.
  final TextInputType? keyboardType;
  // What the platform may fill in, such as the account's email address.
  final Iterable<String>? autofillHints;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radiusSm),
      borderSide: BorderSide(color: colour),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
        const SizedBox(height: Space.xs),
        TextField(
          controller: controller,
          focusNode: focusNode,
          onSubmitted: onSubmitted,
          autofocus: autofocus,
          obscureText: obscure,
          maxLength: maxLength,
          keyboardType: keyboardType,
          autofillHints: autofillHints,
          buildCounter: (_, {required currentLength, required isFocused, maxLength}) => null,
          autocorrect: false,
          enableSuggestions: false,
          style: TextStyle(
            fontSize: Font.ui,
            color: palette.text,
            fontFamily: monospace ? Font.mono : null,
            fontFamilyFallback: monospace ? Font.monoFallback : null,
          ),
          decoration: InputDecoration(
            isDense: true,
            hintText: hint,
            hintStyle: TextStyle(color: palette.faint),
            filled: true,
            fillColor: palette.raised,
            contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 9),
            enabledBorder: border(palette.fieldLine),
            focusedBorder: border(palette.focus),
          ),
        ),
      ],
    );
  }
}

// What went wrong, read out when it shows.
class FailureLine extends StatelessWidget {
  const FailureLine(this.words, {super.key});

  final String words;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: Space.sm),
      child: Semantics(
        liveRegion: true,
        child: Text(
          words,
          style: TextStyle(fontSize: Font.ui, color: palette.error),
        ),
      ),
    );
  }
}

// A read-only value beside its label.
class SettingsValue extends StatelessWidget {
  const SettingsValue(this.words, {super.key});

  final String words;

  @override
  Widget build(BuildContext context) => Text(
    words,
    style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
  );
}

// Reads `load` once, showing a failure with Try again.
mixin Loads<W extends StatefulWidget, T> on State<W> {
  T? loaded;
  String? failure;

  Future<T> load();

  @override
  void initState() {
    super.initState();
    reload();
  }

  Future<void> reload() async {
    setState(() => failure = null);
    try {
      final value = await load();
      if (mounted) setState(() => loaded = value);
    } on Object catch (error) {
      if (mounted) setState(() => failure = failureWords(error));
    }
  }

  List<Widget> loadState(BuildContext context) {
    final palette = Palette.of(context);
    if (failure != null) {
      return [
        FailureLine(failure!),
        const SizedBox(height: Space.sm),
        Align(
          alignment: Alignment.centerLeft,
          child: LabelButton('Try again', onPressed: reload),
        ),
      ];
    }
    if (loaded == null) {
      return [
        Text(
          'Reading…',
          style: TextStyle(fontSize: Font.ui, color: palette.muted),
        ),
      ];
    }
    return const [];
  }
}

// A date as the reader's locale writes it, from Unix seconds.
String dateOf(BuildContext context, int seconds) =>
    MaterialLocalizations.of(context)
        .formatMediumDate(DateTime.fromMillisecondsSinceEpoch(seconds * 1000));
