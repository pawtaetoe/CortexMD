// Rebuilds only when the part of a listenable it selects changes, so a page switch redraws
// the two rows whose mark moved, not every row (docs/05 §6, render scope).
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

class ValueSelector<T, R> extends StatefulWidget {
  const ValueSelector({
    super.key,
    required this.listenable,
    required this.select,
    required this.builder,
    this.child,
  });

  final ValueListenable<T> listenable;
  final R Function(T value) select;
  final Widget Function(BuildContext context, R selected, Widget? child) builder;
  final Widget? child;

  @override
  State<ValueSelector<T, R>> createState() => _ValueSelectorState<T, R>();
}

class _ValueSelectorState<T, R> extends State<ValueSelector<T, R>> {
  late R _selected;

  @override
  void initState() {
    super.initState();
    _selected = widget.select(widget.listenable.value);
    widget.listenable.addListener(_changed);
  }

  @override
  void didUpdateWidget(ValueSelector<T, R> old) {
    super.didUpdateWidget(old);
    if (old.listenable != widget.listenable) {
      old.listenable.removeListener(_changed);
      widget.listenable.addListener(_changed);
    }
    _selected = widget.select(widget.listenable.value);
  }

  @override
  void dispose() {
    widget.listenable.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final selected = widget.select(widget.listenable.value);
    if (selected != _selected) setState(() => _selected = selected);
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _selected, widget.child);
}
