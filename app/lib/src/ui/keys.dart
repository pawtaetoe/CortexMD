// The window's modifier key: ⌘ on Apple platforms, Ctrl elsewhere (the React app's
// ui/keys.js). Every shortcut, its label and a click's open intent go through here.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../state/tabs_state.dart';

bool get appleKeys =>
    defaultTargetPlatform == TargetPlatform.macOS || defaultTargetPlatform == TargetPlatform.iOS;

// `key` with the modifier, and Shift or Alt when asked.
SingleActivator command(LogicalKeyboardKey key, {bool shift = false, bool alt = false}) =>
    SingleActivator(key, control: !appleKeys, meta: appleKeys, shift: shift, alt: alt);

// The shortcut as the platform writes it: "⌘⇧T" or "Ctrl+Shift+T".
String keyLabel(String key, {bool shift = false}) =>
    appleKeys ? '⌘${shift ? '⇧' : ''}$key' : 'Ctrl+${shift ? 'Shift+' : ''}$key';

bool get _commandHeld => appleKeys
    ? HardwareKeyboard.instance.isMetaPressed
    : HardwareKeyboard.instance.isControlPressed;

// Where a click asks a page to open: a new tab behind for the modifier or a middle-click,
// in front with Shift too, else here.
OpenIn clickIntent({bool middle = false}) {
  if (!middle && !_commandHeld) return OpenIn.here;
  return HardwareKeyboard.instance.isShiftPressed ? OpenIn.front : OpenIn.behind;
}
