// The pieces Settings' pages share: a section with its heading and note, rows with lines between
// them, a labelled row, one that opens another page,
// a text field and a password field, a row of fields that adds something, a line saying what
// failed, and a mixin reading what a section shows.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show OverflowBoxFit;

import '../../core/backend.dart';
import '../../state/notices.dart';
import '../kit/app_checkbox.dart';
import '../kit/app_icons.dart';
import '../kit/app_switch.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../kit/field_border.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';

class SettingsSection extends StatelessWidget {
  const SettingsSection({super.key, this.title, this.note, required this.children});

  // None for a page's first section, which the page's own heading names.
  final String? title;
  // What the section is for, under its heading.
  final String? note;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xxl),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (title case final title?) ...[
            const SizedBox(height: Space.md),
            SettingsSectionTitle(title),
          ],
          if (note != null) ...[
            if (title != null) const SizedBox(height: Space.xs),
            Text(
              note!,
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
          ],
          if (title != null || note != null) const SizedBox(height: Space.sm),
          ...children,
        ],
      ),
    );
  }
}

// The name of a part of a page.
class SettingsSectionTitle extends StatelessWidget {
  const SettingsSectionTitle(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Text(
      title,
      style: TextStyle(
        fontSize: Font.body,
        fontWeight: FontWeight.w600,
        color: Palette.of(context).text,
      ),
    ),
  );
}

// Rows one under the other with a line between each two.
class SettingsRows extends StatelessWidget {
  const SettingsRows(this.rows, {super.key});

  final List<Widget> rows;

  @override
  Widget build(BuildContext context) {
    final line = ColoredBox(
      color: Palette.of(context).border,
      child: const SizedBox(height: 1, width: double.infinity),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (at, row) in rows.indexed) ...[
          if (at > 0) line,
          Padding(
            padding: const EdgeInsets.symmetric(vertical: Space.xs),
            child: row,
          ),
        ],
      ],
    );
  }
}

// A row that opens another page: its name, what it is set to now and an arrow. Its fill under
// the pointer reaches past the words, which stay in line with the rows round it.
class SettingsLink extends StatelessWidget {
  const SettingsLink({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.detail,
    this.value,
  });

  static const _past = Space.sm;

  final String label;
  final VoidCallback onPressed;
  final IconData? icon;
  final String? detail;
  final String? value;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = Font.uiFor(context);
    Widget row(double room) => Pressable(
      onPressed: onPressed,
      padding: const EdgeInsets.symmetric(horizontal: _past, vertical: Space.sm),
      child: Row(
        children: [
          if (icon != null) ...[
            Icon(icon, size: 20, color: palette.muted),
            const SizedBox(width: Space.md),
          ],
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  label,
                  style: TextStyle(
                    fontSize: size,
                    fontWeight: icon == null ? FontWeight.w500 : FontWeight.w400,
                    color: palette.text,
                  ),
                ),
                if (detail case final detail?)
                  Text(
                    detail,
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
              ],
            ),
          ),
          const SizedBox(width: Space.md),
          if (value case final value?)
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: room / 2),
              child: Text(
                value,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ),
          const SizedBox(width: Space.xs),
          Icon(AppIcons.collapsed, size: 16, color: palette.faint),
        ],
      ),
    );
    return LayoutBuilder(
      builder: (context, box) => OverflowBox(
        fit: OverflowBoxFit.deferToChild,
        minWidth: box.maxWidth + 2 * _past,
        maxWidth: box.maxWidth + 2 * _past,
        child: row(box.maxWidth),
      ),
    );
  }
}

// The small heading over a group of rows.
class SettingsHeading extends StatelessWidget {
  const SettingsHeading(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Text(
    title,
    style: TextStyle(
      fontSize: Font.small,
      fontWeight: FontWeight.w600,
      color: Palette.of(context).muted,
    ),
  );
}

// A setting's name on the left and its control on the right.
class SettingsRow extends StatelessWidget {
  const SettingsRow({super.key, required this.label, required this.child, this.detail});

  // The narrowest row, in ems of its text, that keeps the control beside its words.
  static const _sideBySideEms = 36.0;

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
          style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w500, color: palette.text),
        ),
        if (detail != null)
          Text(
            detail!,
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
      ],
    );
    // A phone and a row too narrow for both stack the control under its words, so the
    // explanation keeps the full width. A lone switch or box always fits beside them.
    final small = child is AppSwitch || child is AppCheckbox;
    final least = small ? 0.0 : ems(context, _sideBySideEms);
    final row = Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      child: LayoutBuilder(
        builder: (context, box) => isPhone(context) || box.maxWidth < least
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  words,
                  const SizedBox(height: Space.sm),
                  Align(alignment: Alignment.centerLeft, child: child),
                ],
              )
            : Row(
                children: [
                  Expanded(child: words),
                  const SizedBox(width: Space.md),
                  child,
                ],
              ),
      ),
    );
    // A lone switch, box or value is read out once, with its name. Rows of several
    // controls, like a strip of choices, keep a node for each.
    final single = small || child is SettingsValue;
    return single ? MergeSemantics(child: row) : row;
  }
}

// A field's name above it. Screen readers hear the name from the field itself, so they
// skip this one.
class SettingsLabel extends StatelessWidget {
  const SettingsLabel(this.label, {super.key, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      ExcludeSemantics(
        child: Text(
          label,
          style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
        ),
      ),
      const SizedBox(height: Space.xs),
      child,
    ],
  );
}

class SettingsField extends StatefulWidget {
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
    this.suffix,
    this.minLines,
    this.maxLines = 1,
    this.onChanged,
    this.saved,
    this.invalid = false,
  });

  final TextEditingController controller;
  // Wears the Danger outline, as what was typed wasn't taken.
  final bool invalid;
  // What is stored now, for a field that stays open once saved; see TypedText.
  final String? saved;
  // Heard on what the user types, not on text set from code.
  final ValueChanged<String>? onChanged;
  final FocusNode? focusNode;
  // A longer text's box: it opens `minLines` tall and grows to `maxLines` (null: no limit).
  final int? minLines;
  final int? maxLines;
  // Stops typing past this many characters.
  final int? maxLength;
  final bool autofocus;
  // Hides what's typed, for passwords.
  final bool obscure;
  // Named above the field and to screen readers.
  final String label;
  final String? hint;
  // What Enter does. Its future ends once it's done, when a refused save gets the focus back.
  final FutureOr<void> Function(String text)? onSubmitted;
  final bool monospace;
  // The keyboard a phone opens for the field, such as one with @ for email.
  final TextInputType? keyboardType;
  // What the platform may fill in, such as the account's email address.
  final Iterable<String>? autofillHints;
  // A control at the field's end, such as a password's Show.
  final Widget? suffix;

  @override
  State<SettingsField> createState() => _SettingsFieldState();
}

class _SettingsFieldState extends State<SettingsField> {
  FocusNode? _own;

  FocusNode get _focus => widget.focusNode ?? (_own ??= FocusNode());

  // Enter drops the focus, so a second one can't save twice. Text still there afterwards wasn't
  // taken, so the field has the focus back, unless the form closed or something else took it.
  Future<void> _submit(String text) async {
    await widget.onSubmitted?.call(text);
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || !panelOpen(context) || widget.controller.text != text) return;
    if (_focus.enclosingScope?.hasPrimaryFocus ?? false) _focus.requestFocus();
  }

  @override
  void dispose() {
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SettingsLabel(
      widget.label,
      child: Semantics(
        label: widget.label,
        child: TypedText(
          controller: widget.controller,
          saved: widget.saved,
          builder: (onTyped) => TextField(
            controller: widget.controller,
            focusNode: _focus,
            onSubmitted: widget.onSubmitted == null ? null : _submit,
            onChanged: (text) {
              onTyped();
              widget.onChanged?.call(text);
            },
            autofocus: widget.autofocus,
            obscureText: widget.obscure,
            maxLength: widget.maxLength,
            minLines: widget.minLines,
            maxLines: widget.obscure ? 1 : widget.maxLines,
            keyboardType: widget.maxLines == 1 ? widget.keyboardType : TextInputType.multiline,
            autofillHints: widget.autofillHints,
            buildCounter: (_, {required currentLength, required isFocused, maxLength}) => null,
            autocorrect: false,
            enableSuggestions: false,
            style: TextStyle(
              fontSize: Font.ui,
              color: palette.text,
              fontFamily: widget.monospace ? Font.mono : null,
              fontFamilyFallback: widget.monospace ? Font.monoFallback : null,
            ),
            decoration: InputDecoration(
              isDense: true,
              hintText: widget.hint,
              hintStyle: TextStyle(color: palette.faint),
              filled: true,
              fillColor: palette.raised,
              enabledBorder: widget.invalid ? fieldBorder(palette, error: true) : null,
              focusedBorder: widget.invalid
                  ? fieldBorder(palette, focused: true, error: true)
                  : null,
              contentPadding: const EdgeInsets.symmetric(
                horizontal: Space.md,
                vertical: Space.snug,
              ),
              suffixIcon: widget.suffix,
              suffixIconConstraints: const BoxConstraints(),
            ),
          ),
        ),
      ),
    );
  }
}

// Fields side by side with their button at the end, for adding a row; on a phone and in a
// narrow area, one under the other, each across the width.
class AddRow extends StatelessWidget {
  const AddRow({super.key, required this.children});

  // The fields may be wrapped in Expanded to share a row's width; a column drops that.
  final List<Widget> children;

  // The narrowest row, in ems of its text, that keeps the fields side by side.
  static const _sideBySideEms = 28.0;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: Space.lg),
    child: LayoutBuilder(
      builder: (context, box) {
        final stacked = isPhone(context) || box.maxWidth < ems(context, _sideBySideEms);
        return Flex(
          direction: stacked ? Axis.vertical : Axis.horizontal,
          crossAxisAlignment: stacked ? CrossAxisAlignment.stretch : CrossAxisAlignment.end,
          children: [
            for (final (at, child) in children.indexed) ...[
              if (at > 0) SizedBox(width: stacked ? 0 : Space.sm, height: stacked ? Space.sm : 0),
              stacked && child is Expanded ? child.child : child,
            ],
          ],
        );
      },
    ),
  );
}

// Shown under a new password; the server's own rule says when one is refused.
const passwordAdvice =
    'At least 8 characters. A few unrelated words are easy to remember and hard to guess.';

// A password field with Show and Hide. `newPassword` tells autofill to offer a new one
// rather than fill the saved one.
class PasswordField extends StatefulWidget {
  const PasswordField({
    super.key,
    required this.controller,
    this.label = 'Password',
    this.newPassword = false,
    this.onSubmitted,
    this.focusNode,
  });

  final TextEditingController controller;
  final String label;
  final bool newPassword;
  final FutureOr<void> Function(String text)? onSubmitted;
  final FocusNode? focusNode;

  @override
  State<PasswordField> createState() => _PasswordFieldState();
}

class _PasswordFieldState extends State<PasswordField> {
  var _shown = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SettingsField(
      controller: widget.controller,
      focusNode: widget.focusNode,
      label: widget.label,
      obscure: !_shown,
      keyboardType: TextInputType.visiblePassword,
      autofillHints: [widget.newPassword ? AutofillHints.newPassword : AutofillHints.password],
      onSubmitted: widget.onSubmitted,
      suffix: Padding(
        padding: const EdgeInsets.only(right: Space.xs),
        child: Pressable(
          label: _shown ? 'Hide password' : 'Show password',
          onPressed: () => setState(() => _shown = !_shown),
          padding: const EdgeInsets.all(Space.xs),
          child: Icon(
            _shown ? AppIcons.hideSecret : AppIcons.showSecret,
            size: 16,
            color: palette.muted,
          ),
        ),
      ),
    );
  }
}

// What went wrong, read out when it shows.
class FailureLine extends StatelessWidget {
  const FailureLine(this.words, {super.key});

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: Space.sm),
    child: Semantics(liveRegion: true, child: _Failure(words, size: Font.ui)),
  );
}

// A Danger icon and the sentence.
class _Failure extends StatelessWidget {
  const _Failure(this.words, {required this.size, this.maxLines});

  final String words;
  final double size;
  final int? maxLines;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(
          AppIcons.error,
          size: MediaQuery.textScalerOf(context).scale(16),
          color: palette.error,
        ),
        const SizedBox(width: Space.xs),
        Flexible(
          child: Text(
            words,
            maxLines: maxLines,
            overflow: maxLines == null ? null : TextOverflow.ellipsis,
            style: TextStyle(fontSize: size, color: palette.error),
          ),
        ),
      ],
    );
  }
}

// A sheet's room for two lines of what went wrong, so the buttons under it never move. The words
// scroll into sight as they show, and as the keyboard moves the sheet's edge.
class FailureSlot extends StatefulWidget {
  const FailureSlot(this.words, {super.key});

  final String? words;

  @override
  State<FailureSlot> createState() => _FailureSlotState();
}

class _FailureSlotState extends State<FailureSlot> {
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    MediaQuery.viewInsetsOf(context);
    _reveal();
  }

  @override
  void didUpdateWidget(FailureSlot old) {
    super.didUpdateWidget(old);
    if (widget.words != old.words) _reveal();
  }

  void _reveal() {
    if (widget.words == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      // To the top at most, so the buttons below show too where there is room.
      if (mounted) Scrollable.ensureVisible(context);
    });
  }

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(minHeight: Space.sm + MediaQuery.textScalerOf(context).scale(40)),
    child: Semantics(
      liveRegion: true,
      child: Padding(
        padding: const EdgeInsets.only(top: Space.sm),
        child: widget.words == null
            ? const SizedBox.shrink()
            : _Failure(widget.words!, size: Font.small, maxLines: 2),
      ),
    ),
  );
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
    if (!mounted) return;
    setState(() => failure = null);
    try {
      final value = await load();
      if (mounted) setState(() => loaded = value);
    } on Object catch (error) {
      if (mounted) setState(() => failure = failureWords(error));
    }
  }

  List<Widget> loadState(BuildContext context) {
    if (failure != null) return [FailureRetry(failure!, onRetry: reload)];
    if (loaded == null) return const [Skeleton(label: 'Reading', rows: 3)];
    return const [];
  }
}

// One command at a time: `busy` while `work` runs, `failure` set to what went wrong (led by
// "Couldn’t `doing`." when given) and cleared by the next.
mixin RunsBusy<W extends StatefulWidget> on State<W> {
  var busy = false;
  String? failure;

  Future<void> runBusy(Future<void> Function() work, {String? doing}) async {
    setState(() {
      busy = true;
      failure = null;
    });
    try {
      await work();
    } on Object catch (error) {
      final words = failureWords(error);
      if (mounted) setState(() => failure = doing == null ? words : 'Couldn’t $doing. $words');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  // Runs `work` in a panel:
  // - Done, the panel closes with its result, still busy as it fades.
  // - Failed, it stays and says why, led by "Couldn’t `doing`." unless `bare`.
  // - Closed by the user meanwhile, `notices` says a failure and `onLate` gets a result.
  // - Asked again while it runs, as by Enter in a field, it does nothing.
  Future<void> runInPanel<T>(
    Notices notices,
    Future<T> Function() work, {
    required String doing,
    bool bare = false,
    ValueChanged<T>? onLate,
  }) async {
    if (busy) return;
    setState(() {
      busy = true;
      failure = null;
    });
    try {
      final result = await work();
      if (mounted && panelOpen(context)) {
        closePanel(context, result);
      } else {
        onLate?.call(result);
      }
    } on Object catch (error) {
      final why = failureWords(error);
      final full = 'Couldn’t $doing. $why';
      if (!mounted || !panelOpen(context)) return notices.error(full);
      setState(() {
        busy = false;
        failure = bare ? why : full;
      });
    }
  }
}

// What went wrong, with Try again under it.
class FailureRetry extends StatelessWidget {
  const FailureRetry(this.words, {super.key, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      FailureLine(words),
      const SizedBox(height: Space.sm),
      LabelButton('Try again', onPressed: onRetry),
    ],
  );
}

// A date as the reader's locale writes it, from Unix seconds.
String dateOf(BuildContext context, int seconds) =>
    MaterialLocalizations.of(context)
        .formatMediumDate(DateTime.fromMillisecondsSinceEpoch(seconds * 1000));
