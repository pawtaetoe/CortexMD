// What a page of Settings shows only while this device is signed in to a server, and what it
// says until then.
import 'package:flutter/material.dart';

import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

// Loads whether this device is signed in, and again once a join link's sheet closes.
mixin LoadsSignedIn<W extends StatefulWidget> on State<W>, Loads<W, bool> {
  Workspace get workspace;

  @override
  Future<bool> load() async {
    final state = await workspace.backend.serverState();
    return state.enabled && state.signedIn;
  }

  @override
  void initState() {
    super.initState();
    workspace.joinLink.addListener(_joined);
  }

  @override
  void dispose() {
    workspace.joinLink.removeListener(_joined);
    super.dispose();
  }

  void _joined() {
    if (workspace.joinLink.value == null) reload();
  }
}

class WhenSignedIn extends StatefulWidget {
  const WhenSignedIn({super.key, required this.workspace, required this.builder, this.toDo});

  final Workspace workspace;
  // `reread` is for when the sign-in may have changed.
  final Widget Function(BuildContext context, VoidCallback reread) builder;
  // What signing in would let the user do; null shows nothing while signed out.
  final String? toDo;

  @override
  State<WhenSignedIn> createState() => _WhenSignedInState();
}

class _WhenSignedInState extends State<WhenSignedIn>
    with Loads<WhenSignedIn, bool>, LoadsSignedIn<WhenSignedIn> {
  @override
  Workspace get workspace => widget.workspace;

  @override
  Widget build(BuildContext context) {
    if (loaded ?? false) return widget.builder(context, reload);
    final toDo = widget.toDo;
    if (toDo == null) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ...loadState(context),
        if (loaded == false) SignInFirst(workspace: workspace, toDo: toDo),
      ],
    );
  }
}

class SignInFirst extends StatelessWidget {
  const SignInFirst({super.key, required this.workspace, required this.toDo});

  final Workspace workspace;
  final String toDo;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        'Sign in to a server to $toDo.',
        style: TextStyle(fontSize: Font.ui, height: 1.5, color: Palette.of(context).muted),
      ),
      const SizedBox(height: Space.md),
      LabelButton(
        'Go to Account',
        onPressed: () => workspace.settingsPage.value = SettingsPage.account,
      ),
    ],
  );
}
