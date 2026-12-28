// F6 and Shift+F6 take the keyboard round the window's main areas and the newest notice, each
// taking the focus where it was last.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'focus_area.dart';

// The areas, in the order F6 goes through them.
enum KeyPart { sidebar, tabs, view, side, notice }

// A node whose part puts the focus back itself, as the page's text its caret; false when it
// has nowhere to put it.
class ResumingFocusNode extends FocusNode {
  ResumingFocusNode({super.debugLabel, required this.resume});

  final bool Function() resume;
}

// Holds the window's areas and their keys. Above the navigator and the notices, so the keys
// work from both.
class KeyAreas extends StatefulWidget {
  const KeyAreas({super.key, required this.child});

  final Widget child;

  static KeyAreasState? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<_KeyAreasScope>()?.areas;

  @override
  State<KeyAreas> createState() => KeyAreasState();
}

class KeyAreasState extends State<KeyAreas> {
  final _areas = <_KeyAreaState>[];
  // The last focus outside the notices, and the last one inside an area of the window.
  FocusNode? _before;
  FocusNode? _inWindow;

  static FocusNode? get _now => FocusManager.instance.primaryFocus;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_focusMoved);
  }

  @override
  void dispose() {
    FocusManager.instance.removeListener(_focusMoved);
    super.dispose();
  }

  // The innermost area around `node`.
  _KeyAreaState? _around(FocusNode? node) {
    if (node == null) return null;
    for (final outer in node.ancestors) {
      for (final area in _areas) {
        if (identical(area._node, outer)) return area;
      }
    }
    return null;
  }

  void _focusMoved() {
    final now = _now;
    if (now == null) return;
    final area = _around(now);
    area?._last = now;
    if (area?._isNotice ?? false) return;
    // The root has it for a moment as what held it goes.
    if (now != FocusManager.instance.rootScope) _before = now;
    if (area != null) _inWindow = now;
  }

  // Whether `node` is in a dialog, menu or palette over the window.
  bool _over(FocusNode? node) {
    if (node == null || node.parent == null || _around(node) != null) return false;
    final window = _areas.where((area) => !area._isNotice).firstOrNull?._node.enclosingScope;
    return node.nearestScope != window;
  }

  void _step(int by) {
    final now = _now;
    final inNotice = _around(now)?._isNotice ?? false;
    final from = inNotice ? _before : now;
    if (!_over(from)) return _go(_around(now), by);
    // Only the notice shows above a dialog.
    if (inNotice) {
      from!.requestFocus();
    } else {
      _areas.where((area) => area._isNotice && area.widget.active).firstOrNull?._enter();
    }
  }

  // The next area from the one the reader was in, for a command run from the palette.
  void next() => _go(_around(_inWindow), 1);

  void _go(_KeyAreaState? from, int by) {
    final stops = [
      for (final part in KeyPart.values)
        for (final area in _areas)
          if (area.widget.part == part && (area.widget.active || area == from)) area,
    ];
    if (stops.isEmpty) return;
    final at = from == null ? (by > 0 ? -1 : stops.length) : stops.indexOf(from);
    for (var step = 1; step <= stops.length; step++) {
      final area = stops[(at + by * step) % stops.length];
      if (area == from || area._enter()) return;
    }
  }

  // A notice is about to go: the focus in it goes back to where it was, before its action runs,
  // which may move it on.
  void leaveNotice() {
    if (!(_around(_now)?._isNotice ?? false)) return;
    final before = _before;
    if (_around(before)?._enter() ?? false) return;
    if (before != null && before.parent != null && before.canRequestFocus) {
      return before.requestFocus();
    }
    _go(null, 1);
  }

  @override
  Widget build(BuildContext context) => _KeyAreasScope(
    areas: this,
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.f6, includeRepeats: false): () => _step(1),
        const SingleActivator(LogicalKeyboardKey.f6, shift: true, includeRepeats: false): () =>
            _step(-1),
      },
      child: widget.child,
    ),
  );
}

class _KeyAreasScope extends InheritedWidget {
  const _KeyAreasScope({required this.areas, required super.child});

  final KeyAreasState areas;

  @override
  bool updateShouldNotify(_KeyAreasScope old) => areas != old.areas;
}

// One of the areas; `label` names it for screen readers where its child doesn't.
class KeyArea extends StatefulWidget {
  const KeyArea({
    super.key,
    required this.part,
    this.active = true,
    this.label,
    required this.child,
  });

  final KeyPart part;
  // Off for a notice F6 passes over, for a newer one or one with an action.
  final bool active;
  final String? label;
  final Widget child;

  @override
  State<KeyArea> createState() => _KeyAreaState();
}

class _KeyAreaState extends State<KeyArea> {
  final _node = FocusNode(debugLabel: 'Area', canRequestFocus: false, skipTraversal: true);
  KeyAreasState? _areas;
  ModalRoute<Object?>? _route;
  FocusNode? _last;

  bool get _isNotice => widget.part == KeyPart.notice;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void initState() {
    super.initState();
    _join();
  }

  @override
  void activate() {
    super.activate();
    _join();
  }

  @override
  void deactivate() {
    _areas?._areas.remove(this);
    super.deactivate();
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  void _join() {
    _areas = KeyAreas.maybeOf(context);
    _areas?._areas.add(this);
  }

  // Focuses where the reader last was here, else the text, else the first control; false when
  // there is nothing to focus or a dialog covers it.
  bool _enter() {
    if (!(_route?.isCurrent ?? true)) return false;
    final last = _last;
    if (last != null && last.canRequestFocus && last.ancestors.contains(_node)) {
      if (last is ResumingFocusNode) return last.resume();
      // A field scrolls to its own caret.
      final field = last.context?.findAncestorWidgetOfExactType<EditableText>() != null;
      field ? last.requestFocus() : focusInSight(last);
      return true;
    }
    final stops = _node.traversalDescendants.toList();
    for (final node in _node.descendants.whereType<ResumingFocusNode>()) {
      if (node.canRequestFocus && node.resume()) return true;
    }
    final first = firstInArea(stops);
    if (first == null) return false;
    focusInSight(first);
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final area = Focus(focusNode: _node, includeSemantics: false, child: widget.child);
    final label = widget.label;
    if (label == null) return area;
    return Semantics(container: true, explicitChildNodes: true, label: label, child: area);
  }
}
