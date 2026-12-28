// Settings → About on a computer: what the last update check found, Check for updates (or
// Restart to update once one is ready) and whether to check automatically.
import 'package:flutter/material.dart';

import '../../state/updates.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/app_switch.dart';
import 'settings_parts.dart';

class UpdateRows extends StatelessWidget {
  const UpdateRows({super.key, required this.updates});

  final UpdateController updates;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ValueListenableBuilder<UpdateState>(
          valueListenable: updates.state,
          builder: (context, state, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              AnimatedSwitcher(
                duration: Motion.switchFor(context),
                switchInCurve: Motion.curve,
                switchOutCurve: Motion.curve,
                child: switch (state) {
                  UpdateFailed(words: final failure) || UpdateOut(:final failure?) => Align(
                    key: ValueKey(failure),
                    alignment: Alignment.centerLeft,
                    child: FailureLine(failure),
                  ),
                  _ => const SizedBox.shrink(),
                },
              ),
              SettingsRow(
                label: 'Updates',
                detail: _found(context, state),
                // The button's words cross-fade as what it does changes.
                child: AnimatedSwitcher(
                  duration: Motion.switchFor(context),
                  switchInCurve: Motion.curve,
                  switchOutCurve: Motion.curve,
                  child: _button(state),
                ),
              ),
            ],
          ),
        ),
        ValueListenableBuilder<bool>(
          valueListenable: updates.automatic,
          builder: (context, on, _) => SettingsRow(
            label: 'Check for updates automatically',
            detail: 'Looks for a new version when CortexMD opens, then once a day.',
            child: AppSwitch(value: on, onChanged: updates.setAutomatic),
          ),
        ),
      ],
    );
  }

  Widget _button(UpdateState state) => switch (state) {
    UpdateReady() || UpdateRestarting() => LabelButton(
      'Restart to update',
      key: const ValueKey('restart'),
      tone: ButtonTone.primary,
      busy: state is UpdateRestarting,
      onPressed: updates.restart,
    ),
    UpdateOut() => LabelButton(
      'Open download page',
      key: const ValueKey('download'),
      onPressed: updates.openReleasePage,
    ),
    _ => LabelButton(
      'Check for updates',
      key: const ValueKey('check'),
      busy: state is UpdateChecking || state is UpdateDownloading,
      onPressed: updates.check,
    ),
  };

  // What the last check found, in words.
  String _found(BuildContext context, UpdateState state) => switch (state) {
    UpdateChecking() => 'Checking for updates…',
    UpdateDownloading(:final version) => 'Downloading CortexMD $version…',
    UpdateReady(:final version) => 'CortexMD $version is ready. Restart to update.',
    UpdateRestarting(:final version) => 'Restarting into CortexMD $version…',
    UpdateOut(:final version) => 'CortexMD $version is out. Download it from its page.',
    UpdateCurrent() => 'You have the latest version. ${_lastChecked(context)}',
    UpdateIdle() || UpdateFailed() => _lastChecked(context),
  };

  String _lastChecked(BuildContext context) {
    final at = updates.lastChecked;
    if (at == null) return 'Not checked yet.';
    final words = MaterialLocalizations.of(context);
    return 'Last checked ${words.formatMediumDate(at)}, '
        '${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}.';
  }
}
