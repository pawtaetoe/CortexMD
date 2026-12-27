// Naming someone to invite, for the Share dialog and a space's Members: typing suggests people
// by name or email, and any address can be a new guest. Nobody is invited by a typed name
// alone, as two people can share it: a person is picked from the list, where their address
// shows.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../rust/api/sharing.dart';
import '../../state/share_state.dart';
import '../kit/buttons.dart';
import '../kit/chosen_row.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import '../settings/settings_parts.dart';

// Said when what was typed is neither a pick nor an address.
const pickSomeone = 'Pick someone from the list, or type their email address.';

class InviteField extends StatefulWidget {
  const InviteField({
    super.key,
    required this.people,
    required this.action,
    required this.level,
    required this.busy,
    required this.guestDetail,
    this.peerNote,
    required this.onInvite,
  });

  final ValueListenable<List<PickPerson>> people;
  // The button's word, which also starts the suggestion for a new guest.
  final String action;
  // The button picking what they may do.
  final Widget level;
  final bool busy;
  // Said under the suggestion for a new guest.
  final String guestDetail;
  // Said after a peer's address.
  final String? peerNote;
  // Invites `person`, or whoever was typed when none is picked; whether it worked. One at a
  // time.
  final Future<bool> Function(PickPerson? person, String typed) onInvite;

  @override
  State<InviteField> createState() => _InviteFieldState();
}

class _InviteFieldState extends State<InviteField> {
  final _who = TextEditingController();
  final _focus = FocusNode();
  // The person picked and the words the field shows for them; null once it shows others.
  ({PickPerson person, String shown})? _picked;
  // The suggestion the arrow keys are on: the matches in order, then the guest; -1 for none.
  var _active = -1;
  // An invite is on its way; `busy` also ends with other changes.
  var _sending = false;

  @override
  void initState() {
    super.initState();
    _who.addListener(_onTyped);
    // Arriving late, they'd put someone else where the arrows are.
    widget.people.addListener(_clearActive);
  }

  @override
  void dispose() {
    widget.people.removeListener(_clearActive);
    _who.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _clearActive() => setState(() => _active = -1);

  void _onTyped() {
    if (_picked?.shown != _who.text.trim()) _picked = null;
    _clearActive();
  }

  List<PickPerson> _matches(List<PickPerson> people) {
    final typed = _who.text.trim().toLowerCase();
    if (typed.isEmpty || _picked != null) return const [];
    return [
      for (final person in people)
        if (person.name.toLowerCase().contains(typed) || person.email.toLowerCase().contains(typed))
          person,
    ].take(5).toList();
  }

  // The name, or the email when the name is missing, another's too, or itself an address.
  String _shownFor(PickPerson person) {
    final name = person.name.trim();
    final shared = widget.people.value.any(
      (other) => other != person && other.name.trim().toLowerCase() == name.toLowerCase(),
    );
    return name.isEmpty || shared || isEmail(name) ? person.email.trim() : name;
  }

  void _pick(PickPerson person) {
    final shown = _shownFor(person);
    setState(() => _picked = (person: person, shown: shown));
    _who.text = shown;
  }

  // Moves through the suggestions, the guest last when there is one.
  void _step(int by, List<PickPerson> matches, int count) {
    setState(() => _active = _active < 0 ? (by > 0 ? 0 : count - 1) : (_active + by) % count);
    final name = _active < matches.length
        ? _shownFor(matches[_active])
        : '${widget.action} ${_who.text.trim()}';
    sayChosen(context, name, _active, count);
  }

  // Enter takes the person the arrows are on; otherwise it invites what is typed.
  void _submit(List<PickPerson> matches) {
    // Enter took the focus away, and the arrows or Enter come next; a phone's keyboard goes.
    if (!isTouch(context)) _focus.requestFocus();
    if (_active >= 0 && _active < matches.length) {
      _pick(matches[_active]);
    } else {
      _invite();
    }
  }

  Future<void> _invite() async {
    final typed = _who.text.trim();
    if (_sending || typed.isEmpty) return;
    setState(() => _sending = true);
    final done = await widget.onInvite(_picked?.person, typed);
    if (!mounted) return;
    setState(() => _sending = false);
    // Whoever was typed meanwhile stays.
    if (done && _who.text.trim() == typed) _who.clear();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final typed = _who.text.trim();
    return ValueListenableBuilder<List<PickPerson>>(
      valueListenable: widget.people,
      builder: (context, people, _) {
        final matches = _matches(people);
        final guest =
            _picked == null &&
            isEmail(typed) &&
            !people.any((person) => person.email.toLowerCase() == typed.toLowerCase());
        final count = matches.length + (guest ? 1 : 0);
        final field = CallbackShortcuts(
          bindings: {
            if (count > 0) ...{
              const SingleActivator(LogicalKeyboardKey.arrowDown): () => _step(1, matches, count),
              const SingleActivator(LogicalKeyboardKey.arrowUp): () => _step(-1, matches, count),
            },
          },
          child: SettingsField(
            controller: _who,
            focusNode: _focus,
            label: 'Name or email',
            hint: 'grace@example.com',
            onSubmitted: (_) => _submit(matches),
          ),
        );
        final invite = LabelButton(
          widget.action,
          tone: ButtonTone.primary,
          busy: widget.busy || _sending,
          onPressed: typed.isEmpty ? null : _invite,
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // A phone has no width for all three side by side.
            if (isPhone(context)) ...[
              field,
              const SizedBox(height: Space.sm),
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [widget.level, invite],
              ),
            ] else
              Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(child: field),
                  const SizedBox(width: Space.sm),
                  widget.level,
                  const SizedBox(width: Space.sm),
                  invite,
                ],
              ),
            if (count > 0)
              Semantics(
                container: true,
                explicitChildNodes: true,
                label: 'Suggestions',
                child: Container(
                  margin: const EdgeInsets.only(top: Space.xs),
                  padding: const EdgeInsets.all(Space.xs),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    borderRadius: BorderRadius.circular(Space.radiusSm),
                    border: Border.all(color: palette.border),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (at, person) in matches.indexed)
                        ChosenBar(
                          chosen: at == _active,
                          child: Pressable(
                            selected: at == _active,
                            onPressed: () => _pick(person),
                            child: PersonLine(
                              name: person.name,
                              detail: person.peer && widget.peerNote != null
                                  ? '${person.email}, ${widget.peerNote}'
                                  : person.email,
                            ),
                          ),
                        ),
                      if (guest)
                        ChosenBar(
                          chosen: matches.length == _active,
                          child: Pressable(
                            selected: matches.length == _active,
                            onPressed: _invite,
                            child: PersonLine(
                              name: '${widget.action} $typed',
                              detail: widget.guestDetail,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

// A person beside their level, or above it where the words would leave a name no room.
class PersonRow extends StatelessWidget {
  const PersonRow({super.key, required this.person, required this.level});

  final Widget person;
  final Widget level;

  // At the reader's text size: a level's words and a short name.
  static const _beside = 240.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) => room.maxWidth < MediaQuery.textScalerOf(context).scale(_beside)
        ? Column(crossAxisAlignment: CrossAxisAlignment.start, children: [person, level])
        : Row(
            children: [
              Expanded(child: person),
              level,
            ],
          ),
  );
}

class PersonLine extends StatelessWidget {
  const PersonLine({super.key, required this.name, required this.detail, this.badge});

  final String name;
  final String detail;
  final String? badge;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Flexible(
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            if (badge != null) ...[
              const SizedBox(width: Space.tight),
              Text(
                badge!,
                style: TextStyle(fontSize: Font.small, color: palette.faint),
              ),
            ],
          ],
        ),
        // Whole: the address tells apart two people with one name.
        Text(
          detail,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
      ],
    );
  }
}
