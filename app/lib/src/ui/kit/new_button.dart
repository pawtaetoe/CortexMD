import 'package:flutter/widgets.dart';

import '../layout.dart';
import 'app_icon_button.dart';
import 'app_icons.dart';
import 'buttons.dart';
import 'tokens.dart';

// A view's button that makes something new: its name on a computer, a plain + on a phone.
class NewButton extends StatelessWidget {
  const NewButton(this.label, {super.key, required this.onPressed});

  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => isPhone(context)
      ? AppIconButton(
          icon: AppIcons.add,
          label: label,
          color: Palette.of(context).text,
          onPressed: onPressed,
        )
      : LabelButton(label, tone: ButtonTone.primary, onPressed: onPressed);
}
