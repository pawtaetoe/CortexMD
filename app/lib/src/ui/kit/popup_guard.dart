part of 'popup.dart';

// Closes the panel at `context` as the user asks to: what is typed there and not saved is
// asked about first. Escape, a click outside and Back do the same. False when it stays open.
Future<bool> askToClose(BuildContext context) async {
  final guard = context.findAncestorStateOfType<_TypedGuardState>();
  return guard == null ? Navigator.of(context).maybePop() : guard.close();
}

// Closes the panel at `context`, its work done, with anything opened over it meanwhile: a menu,
// or the question whether to discard.
void closePanel<T>(BuildContext context, [T? result]) {
  final panel = ModalRoute.of(context);
  Navigator.of(context)
    ..popUntil((route) => route == panel)
    ..pop(result);
}

// Whether what is typed, and saved nowhere, may go.
Future<bool> confirmDiscard(BuildContext context) => confirm(
  context,
  title: 'Discard what you typed?',
  body: 'Anything not saved yet is lost.',
  cancel: 'Keep editing',
  action: 'Discard',
);

// Around a popup's content: asks before what is typed in its `TypedText` fields is lost.
class _TypedGuard extends StatefulWidget {
  const _TypedGuard({super.key, required this.child});

  final Widget child;

  @override
  State<_TypedGuard> createState() => _TypedGuardState();
}

class _TypedGuardState extends State<_TypedGuard> {
  final _fields = <_TypedTextState>{};

  bool get holdsTyped => _fields.any((field) => field.typed);

  // Whether it closed; a panel already fading out is left alone.
  Future<bool> close() async {
    if (!mounted || !panelOpen(context)) return false;
    if (holdsTyped) {
      final sure = await confirmDiscard(context);
      // Saved and closed meanwhile.
      if (!sure || !mounted || !panelOpen(context)) return false;
      _fields.clear();
    }
    closePanel<Object?>(context);
    return true;
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: false,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) close();
    },
    child: widget.child,
  );
}

// A text field whose words the popup around it asks about before it closes. The field `builder`
// makes calls `onTyped` with what the user types, not with text set from code.
class TypedText extends StatefulWidget {
  const TypedText({super.key, required this.controller, required this.builder, this.saved});

  final TextEditingController controller;
  // What is stored now, for a field that stays open once saved; its first text otherwise.
  final String? saved;
  final Widget Function(VoidCallback onTyped) builder;

  @override
  State<TypedText> createState() => _TypedTextState();
}

class _TypedTextState extends State<TypedText> {
  _TypedGuardState? _guard;
  late final _initial = widget.controller.text;
  var _touched = false;

  bool get typed {
    final text = widget.controller.text.trim();
    return _touched && text.isNotEmpty && text != (widget.saved ?? _initial).trim();
  }

  @override
  void initState() {
    super.initState();
    _initial;
    _guard = context.findAncestorStateOfType<_TypedGuardState>()?.._fields.add(this);
  }

  @override
  void dispose() {
    _guard?._fields.remove(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(() => _touched = true);
}
