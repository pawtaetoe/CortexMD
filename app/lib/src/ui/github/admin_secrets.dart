// Secrets and variables (docs/04 §5). A secret's value goes in a masked field, cleared once
// GitHub has it and when left, and is never shown, logged or copied; GitHub only lists names.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../core/repo_admin_calls.dart';
import '../../rust/api/github_admin.dart';
import '../../state/notices.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../confirm.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'admin_view.dart';
import 'lock_parts.dart';

// Without environments, only the repository's own secrets and variables are offered.
Future<List<String>> _environmentsOf(RepoAdminCalls admin, String repo) async {
  try {
    return await admin.environments(repo);
  } on Object {
    return const [];
  }
}

// The repository's own, or one of its Actions environments'.
class _EnvironmentButton extends StatelessWidget {
  const _EnvironmentButton({
    required this.environments,
    required this.chosen,
    required this.onChosen,
  });

  final List<String> environments;
  final String? chosen;
  final ValueChanged<String?> onChosen;

  @override
  Widget build(BuildContext context) => MenuButton(
    chosen == null ? 'Repository' : 'Environment $chosen',
    name: 'Where',
    entries: [
      MenuEntry('Repository', () => onChosen(null), checked: chosen == null),
      for (final each in environments)
        MenuEntry('Environment $each', () => onChosen(each), checked: each == chosen),
    ],
  );
}

class SecretsArea extends StatefulWidget {
  const SecretsArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<SecretsArea> createState() => _SecretsAreaState();
}

class _SecretsAreaState extends State<SecretsArea> with Loads<SecretsArea, List<SecretName>> {
  var _kind = 'actions';
  String? _environment;
  var _environments = <String>[];
  final _name = TextEditingController();
  final _value = TextEditingController();
  var _busy = false;

  SecretPlace get _place =>
      SecretPlace(kind: _kind, environment: _kind == 'actions' ? _environment : null);

  @override
  Future<List<SecretName>> load() async {
    final admin = widget.workspace.backend.repoAdmin;
    if (_environments.isEmpty) _environments = await _environmentsOf(admin, widget.repo);
    return admin.secrets(widget.repo, _place);
  }

  @override
  void dispose() {
    _name.dispose();
    _value.clear();
    _value.dispose();
    super.dispose();
  }

  String get _where => _place.environment == null
      ? '${_kind == 'actions' ? 'Actions' : 'Dependabot'} secrets'
      : 'the ${_place.environment} environment';

  Future<void> _set(String name, String value) async {
    if (name.isEmpty || value.isEmpty) {
      widget.workspace.notices.error('Give the secret a name and a value.');
      return;
    }
    setState(() => _busy = true);
    final done = await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.setSecret(widget.repo, _place, name, value),
      'Saved the secret $name.',
    );
    if (!mounted) return;
    if (done) {
      _name.clear();
      _value.clear();
    }
    setState(() => _busy = false);
    await reload();
  }

  // Add secret: a name already in use asks first, as its old value is gone for good.
  Future<void> _add() async {
    final (name, value) = (_name.text.trim(), _value.text);
    // GitHub keeps names in capitals.
    final stored = name.toUpperCase();
    final taken = loaded?.any((each) => each.name.toUpperCase() == stored) ?? false;
    if (taken && value.isNotEmpty) {
      final sure = await confirm(
        context,
        title: 'Replace $stored?',
        body: 'Its old value can’t be brought back.',
        action: 'Replace',
      );
      if (!sure || !mounted) return;
    }
    await _set(name, value);
  }

  // Another place's secrets; the old list goes, as its names aren't this place's.
  void _show(VoidCallback choose) {
    setState(() {
      choose();
      loaded = null;
    });
    reload();
  }

  Future<void> _replace(SecretName secret) {
    final place = _place;
    return showPanel<void>(
      context,
      (context) => _NewValuePanel(
        name: secret.name,
        notices: widget.workspace.notices,
        save: (value) async {
          await widget.workspace.backend.repoAdmin.setSecret(
            widget.repo,
            place,
            secret.name,
            value,
          );
          unawaited(reload());
        },
      ),
    );
  }

  Future<void> _delete(SecretName secret) async {
    final sure = await confirm(
      context,
      title: 'Delete the secret ${secret.name}?',
      body:
          'It’s removed from $_where in ${widget.repo}. Workflows that use it fail until it’s '
          'added again.',
      action: 'Delete secret',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.deleteSecret(widget.repo, _place, secret.name),
      'Deleted the secret ${secret.name}.',
    );
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final secrets = loaded;
    return AreaColumn(
      title: 'Secrets',
      note: 'Values workflows read, such as deploy keys. GitHub never shows a value again once saved.',
      children: [
        // Wraps under the strip where they don't fit side by side, as on a phone.
        Wrap(
          spacing: Space.md,
          runSpacing: Space.sm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            // Shrinks only where even a line of its own is too narrow (very large text).
            FittedBox(
              fit: BoxFit.scaleDown,
              child: ChoiceStrip<String>(
                label: 'Secrets for',
                values: const ['actions', 'dependabot'],
                nameOf: (kind) => kind == 'actions' ? 'Actions' : 'Dependabot',
                chosen: _kind,
                onChosen: (kind) => _show(() => _kind = kind),
              ),
            ),
            if (_kind == 'actions' && _environments.isNotEmpty)
              _EnvironmentButton(
                environments: _environments,
                chosen: _environment,
                onChosen: (environment) => _show(() => _environment = environment),
              ),
          ],
        ),
        const SizedBox(height: Space.md),
        ...loadState(context),
        if (secrets != null && secrets.isEmpty) NoneYet('No secrets in $_where yet.'),
        if (secrets != null)
          for (final secret in secrets)
            SettingsRow(
              label: secret.name,
              detail: 'Updated ${isoDate(context, secret.updatedAt)}',
              child: Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  LockedButton(
                    'Replace…',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    onPressed: () => _replace(secret),
                  ),
                  LockedButton(
                    'Delete…',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    onPressed: () => _delete(secret),
                  ),
                ],
              ),
            ),
        AddRow(
          children: [
            Expanded(
              child: SettingsField(
                controller: _name,
                label: 'Name',
                hint: 'DEPLOY_TOKEN',
                monospace: true,
              ),
            ),
            Expanded(
              child: SettingsField(controller: _value, label: 'Value', obscure: true),
            ),
            LockedButton(
              'Add secret',
              workspace: widget.workspace,
              repo: widget.repo,
              tone: ButtonTone.primary,
              busy: _busy,
              // Until the names are read, a name in use can't be told.
              onPressed: secrets == null ? null : _add,
            ),
          ],
        ),
      ],
    );
  }
}

// A new value for a secret, masked. It saves it and closes, or stays and says why not.
class _NewValuePanel extends StatefulWidget {
  const _NewValuePanel({required this.name, required this.notices, required this.save});

  final String name;
  final Notices notices;
  final Future<void> Function(String value) save;

  @override
  State<_NewValuePanel> createState() => _NewValuePanelState();
}

class _NewValuePanelState extends State<_NewValuePanel> with RunsBusy<_NewValuePanel> {
  final _value = TextEditingController();

  @override
  void dispose() {
    _value.clear();
    _value.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final (name, value) = (widget.name, _value.text);
    if (busy || value.isEmpty) return;
    await runInPanel(widget.notices, () async {
      await widget.save(value);
      widget.notices.say('Saved the secret $name.');
    }, doing: 'save the secret $name');
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'Replace ${widget.name}',
    child: Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelHeading('Replace ${widget.name}', onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.md),
          SettingsField(
            controller: _value,
            label: 'New value',
            obscure: true,
            autofocus: true,
            onSubmitted: (_) => _save(),
          ),
          if (failure case final failure?) FailureLine(failure),
          const SizedBox(height: Space.xl),
          Align(
            alignment: Alignment.centerRight,
            child: LabelButton(
              'Save secret',
              tone: ButtonTone.primary,
              busy: busy,
              onPressed: _save,
            ),
          ),
        ],
      ),
    ),
  );
}

class VariablesArea extends StatefulWidget {
  const VariablesArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<VariablesArea> createState() => _VariablesAreaState();
}

class _VariablesAreaState extends State<VariablesArea>
    with Loads<VariablesArea, List<ActionsVariable>> {
  String? _environment;
  var _environments = <String>[];
  final _name = TextEditingController();
  final _value = TextEditingController();
  var _busy = false;

  @override
  Future<List<ActionsVariable>> load() async {
    final admin = widget.workspace.backend.repoAdmin;
    if (_environments.isEmpty) _environments = await _environmentsOf(admin, widget.repo);
    return admin.variables(widget.repo, _environment);
  }

  @override
  void dispose() {
    _name.dispose();
    _value.dispose();
    super.dispose();
  }

  Future<void> _set(String name, String value) async {
    if (name.isEmpty) {
      widget.workspace.notices.error('Give the variable a name.');
      return;
    }
    setState(() => _busy = true);
    final done = await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.setVariable(widget.repo, _environment, name, value),
      'Saved the variable $name.',
    );
    if (!mounted) return;
    if (done) {
      _name.clear();
      _value.clear();
    }
    setState(() => _busy = false);
    await reload();
  }

  Future<void> _delete(ActionsVariable variable) async {
    final sure = await confirm(
      context,
      title: 'Delete the variable ${variable.name}?',
      body:
          'Workflows in ${widget.repo} that read ${variable.name} get nothing until it’s added again.',
      action: 'Delete variable',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.deleteVariable(
        widget.repo,
        _environment,
        variable.name,
      ),
      'Deleted the variable ${variable.name}.',
    );
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final variables = loaded;
    return AreaColumn(
      title: 'Variables',
      note: 'Plain settings workflows read, shown here as they are.',
      children: [
        if (_environments.isNotEmpty)
          Align(
            alignment: Alignment.centerLeft,
            child: _EnvironmentButton(
              environments: _environments,
              chosen: _environment,
              onChosen: (environment) {
                setState(() => _environment = environment);
                reload();
              },
            ),
          ),
        const SizedBox(height: Space.sm),
        ...loadState(context),
        if (variables != null && variables.isEmpty) const NoneYet('No variables yet.'),
        if (variables != null)
          for (final variable in variables)
            SettingsRow(
              label: variable.name,
              detail: variable.value,
              child: Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  LabelButton(
                    'Edit',
                    onPressed: () {
                      _name.text = variable.name;
                      _value.text = variable.value;
                    },
                  ),
                  LockedButton(
                    'Delete…',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    onPressed: () => _delete(variable),
                  ),
                ],
              ),
            ),
        AddRow(
          children: [
            Expanded(
              child: SettingsField(
                controller: _name,
                label: 'Name',
                hint: 'NODE_VERSION',
                monospace: true,
              ),
            ),
            Expanded(
              child: SettingsField(controller: _value, label: 'Value'),
            ),
            LockedButton(
              'Save variable',
              workspace: widget.workspace,
              repo: widget.repo,
              tone: ButtonTone.primary,
              busy: _busy,
              onPressed: () => _set(_name.text.trim(), _value.text),
            ),
          ],
        ),
      ],
    );
  }
}
