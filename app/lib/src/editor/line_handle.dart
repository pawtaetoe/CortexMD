// What a mounted row of the editor holds: its shape to listen to and, for a text line, the
// controller, focus node and key of its EditableText. Made when the row is built and
// dropped when the lazy list lets it go.
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'line_shape.dart';
import 'line_text_controller.dart';

class LineHandle {
  LineHandle({required this.lineId, required LineShape shape, this.controller})
    : shape = ValueNotifier(shape),
      focusNode = controller == null ? null : FocusNode(debugLabel: 'line $lineId');

  final int lineId;
  final ValueNotifier<LineShape> shape;
  final LineTextController? controller;
  final FocusNode? focusNode;
  final editableKey = GlobalKey<EditableTextState>();
  // An atom line inside the selection.
  final selected = ValueNotifier(false);
  // In the whole blocks selected with Esc.
  final blockSelected = ValueNotifier(false);
  // Shown by a toggle opening or a section unfolding, so the row fades in as it shows.
  var revealed = false;
  // Below the lines the last toggle or unfold showed, so the row slides down with them.
  var below = false;

  RenderEditable? get render {
    final state = editableKey.currentState;
    if (state == null || !state.mounted) return null;
    final render = state.renderEditable;
    return render.attached && render.hasSize ? render : null;
  }

  void dispose() {
    shape.dispose();
    controller?.dispose();
    focusNode?.dispose();
    selected.dispose();
    blockSelected.dispose();
  }
}
