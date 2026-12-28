// Actions runs and workflows, and webhooks with their deliveries (docs/04 §5). A webhook's
// secret goes in a masked field, cleared once GitHub has it, and is never shown again.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../rust/api/github_admin.dart';
import '../../state/notices.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../confirm.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'admin_details.dart';
import 'admin_view.dart';
import 'github_words.dart';
import 'lock_parts.dart';
import 'run_actions.dart';

class ActionsArea extends StatefulWidget {
  const ActionsArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<ActionsArea> createState() => _ActionsAreaState();
}

class _ActionsAreaState extends State<ActionsArea>
    with Loads<ActionsArea, (WorkflowRuns, List<RepoWorkflow>)> {
  var _page = 1;

  @override
  Future<(WorkflowRuns, List<RepoWorkflow>)> load() async {
    final admin = widget.workspace.backend.repoAdmin;
    return (await admin.runs(widget.repo, _page), await admin.workflows(widget.repo));
  }

  // What started a run, in words; GitHub's own name for one not listed.
  static const _events = {
    'push': 'After a push',
    'pull_request': 'For a change request',
    'schedule': 'On a schedule',
    'workflow_dispatch': 'Started by hand',
  };

  Future<void> _rerun(WorkflowRun run) async {
    await rerunRun(widget.workspace, widget.repo, run.id, run.name);
    await reload();
  }

  Future<void> _cancel(WorkflowRun run) async {
    await cancelRun(
      context,
      widget.workspace,
      widget.repo,
      run.id,
      workflow: run.name,
      branch: run.branch,
    );
    await reload();
  }

  Future<void> _dispatch(RepoWorkflow workflow) => showPanel<void>(
    context,
    (context) => _DispatchPanel(
      workflow: workflow,
      notices: widget.workspace.notices,
      start: (ref, inputs) async {
        await widget.workspace.backend.repoAdmin.dispatch(widget.repo, workflow.id, ref, inputs);
        unawaited(reload());
      },
    ),
  );

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final loaded = this.loaded;
    return AreaColumn(
      title: 'Actions',
      note: 'Recent workflow runs, newest first, and the workflows you can start by hand.',
      children: [
        ...loadState(context),
        if (loaded != null) ...[
          for (final workflow in loaded.$2.where((workflow) => workflow.dispatchable))
            SettingsRow(
              label: workflow.name,
              detail: workflow.path,
              child: LockedButton(
                'Run workflow…',
                workspace: widget.workspace,
                repo: widget.repo,
                onPressed: () => _dispatch(workflow),
              ),
            ),
          if (loaded.$2.any((workflow) => workflow.dispatchable)) const SizedBox(height: Space.lg),
          if (loaded.$1.runs.isEmpty) const NoneYet('No runs yet.'),
          for (final run in loaded.$1.runs)
            SettingsRow(
              label: '${run.name ?? 'Run'}: ${runStateWords(run.status, run.conclusion)}',
              detail: [
                ?run.branch,
                _events[run.event] ?? run.event,
                isoDate(context, run.createdAt),
              ].join(', '),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (canRerun(run.conclusion))
                    LockedButton(
                      'Re-run failed jobs',
                      workspace: widget.workspace,
                      repo: widget.repo,
                      onPressed: () => _rerun(run),
                    ),
                  if (canCancel(run.status))
                    LockedButton(
                      'Cancel…',
                      workspace: widget.workspace,
                      repo: widget.repo,
                      onPressed: () => _cancel(run),
                    ),
                ],
              ),
            ),
          Row(
            children: [
              if (_page > 1)
                LabelButton(
                  'Newer',
                  onPressed: () {
                    _page--;
                    reload();
                  },
                ),
              const SizedBox(width: Space.sm),
              if (loaded.$1.more)
                LabelButton(
                  'Older',
                  onPressed: () {
                    _page++;
                    reload();
                  },
                ),
              const Spacer(),
              Text(
                'Page $_page',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ],
          ),
        ],
      ],
    );
  }
}

// The branch and inputs to start a workflow with. It starts it and closes, or stays and says
// why not.
class _DispatchPanel extends StatefulWidget {
  const _DispatchPanel({required this.workflow, required this.notices, required this.start});

  final RepoWorkflow workflow;
  final Notices notices;
  final Future<void> Function(String ref, List<(String, String)> inputs) start;

  @override
  State<_DispatchPanel> createState() => _DispatchPanelState();
}

class _DispatchPanelState extends State<_DispatchPanel> with RunsBusy<_DispatchPanel> {
  final _ref = TextEditingController(text: 'main');
  late final _inputs = {
    for (final input in widget.workflow.inputs)
      input.name: TextEditingController(text: input.default_ ?? ''),
  };

  @override
  void dispose() {
    _ref.dispose();
    for (final field in _inputs.values) {
      field.dispose();
    }
    super.dispose();
  }

  Future<void> _start() async {
    final missing = widget.workflow.inputs.where(
      (input) => input.required_ && _inputs[input.name]!.text.trim().isEmpty,
    );
    final ref = _ref.text.trim();
    if (ref.isEmpty || missing.isNotEmpty) {
      setState(
        () => failure = missing.isEmpty
            ? 'Name the branch or tag to run on.'
            : 'Fill in ${missing.first.name}.',
      );
      return;
    }
    final name = widget.workflow.name;
    final inputs = [
      for (final MapEntry(:key, :value) in _inputs.entries)
        if (value.text.isNotEmpty) (key, value.text),
    ];
    await runInPanel(widget.notices, () async {
      await widget.start(ref, inputs);
      widget.notices.say('Started $name on $ref.');
    }, doing: 'start $name');
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'Run ${widget.workflow.name}',
    child: Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelHeading('Run ${widget.workflow.name}', onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.md),
          SettingsField(controller: _ref, label: 'Branch or tag', autofocus: true),
          for (final input in widget.workflow.inputs) ...[
            const SizedBox(height: Space.md),
            SettingsField(
              controller: _inputs[input.name]!,
              label: '${input.name}${input.required_ ? '' : ' (optional)'}',
              hint: input.options.isEmpty ? input.description : input.options.join(', '),
            ),
          ],
          if (failure case final failure?) FailureLine(failure),
          const SizedBox(height: Space.xl),
          Align(
            alignment: Alignment.centerRight,
            child: LabelButton(
              'Run workflow',
              tone: ButtonTone.primary,
              busy: busy,
              onPressed: _start,
            ),
          ),
        ],
      ),
    ),
  );
}

class WebhooksArea extends StatefulWidget {
  const WebhooksArea({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<WebhooksArea> createState() => _WebhooksAreaState();
}

class _WebhooksAreaState extends State<WebhooksArea> with Loads<WebhooksArea, List<RepoHook>> {
  final _url = TextEditingController();
  final _secret = TextEditingController();
  final _events = TextEditingController(text: 'push');
  var _busy = false;
  // The webhook whose deliveries show, by id.
  int? _viewing;

  @override
  Future<List<RepoHook>> load() => widget.workspace.backend.repoAdmin.hooks(widget.repo);

  @override
  void dispose() {
    _url.dispose();
    _secret.clear();
    _secret.dispose();
    _events.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final url = _url.text.trim();
    final events = [
      for (final event in _events.text.split(','))
        if (event.trim().isNotEmpty) event.trim(),
    ];
    if (url.isEmpty || events.isEmpty) {
      widget.workspace.notices.error('Give the webhook an address and at least one event.');
      return;
    }
    setState(() => _busy = true);
    final secret = _secret.text.isEmpty ? null : _secret.text;
    final done = await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.addHook(
        widget.repo,
        url,
        secret: secret,
        events: events,
      ),
      'Added the webhook to $url.',
    );
    if (!mounted) return;
    if (done) {
      _url.clear();
      _secret.clear();
    }
    setState(() => _busy = false);
    await reload();
  }

  Future<void> _delete(RepoHook hook) async {
    final sure = await confirm(
      context,
      title: 'Delete the webhook to ${hook.url ?? 'this address'}?',
      body: 'GitHub stops telling it about ${hook.events.join(', ')} in ${widget.repo}.',
      action: 'Delete webhook',
    );
    if (!sure) return;
    await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.deleteHook(widget.repo, hook.id),
      'Deleted the webhook.',
    );
    await reload();
  }

  @override
  Widget build(BuildContext context) {
    final hooks = loaded;
    return AreaColumn(
      title: 'Webhooks',
      note: 'Addresses GitHub tells when something happens in this repository.',
      children: [
        ...loadState(context),
        if (hooks != null && hooks.isEmpty) const NoneYet('No webhooks yet.'),
        if (hooks != null)
          for (final hook in hooks) ...[
            SettingsRow(
              label: hook.url ?? 'A webhook',
              detail:
                  '${hook.events.join(', ')}${hook.active ? '' : ', off'}'
                  '${hook.lastStatus == null ? '' : ', last answered ${hook.lastStatus}'}',
              // Wraps to a second line where the three don't fit, as on a phone.
              child: Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  LockedButton(
                    'Ping',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    onPressed: () => adminAct(
                      widget.workspace,
                      () => widget.workspace.backend.repoAdmin.pingHook(widget.repo, hook.id),
                      'Sent a ping to ${hook.url ?? 'the webhook'}.',
                    ),
                  ),
                  Semantics(
                    expanded: _viewing == hook.id,
                    child: LabelButton(
                      _viewing == hook.id ? 'Hide deliveries' : 'Deliveries',
                      onPressed: () =>
                          setState(() => _viewing = _viewing == hook.id ? null : hook.id),
                    ),
                  ),
                  LockedButton(
                    'Delete…',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    onPressed: () => _delete(hook),
                  ),
                ],
              ),
            ),
            Reveal(
              open: _viewing == hook.id,
              child: HookDeliveries(
                key: ValueKey(hook.id),
                workspace: widget.workspace,
                repo: widget.repo,
                hook: hook,
              ),
            ),
          ],
        AddRow(
          children: [
            Expanded(
              flex: 2,
              child: SettingsField(
                controller: _url,
                label: 'Address',
                hint: 'https://hooks.example.com',
              ),
            ),
            Expanded(
              child: SettingsField(controller: _secret, label: 'Secret (optional)', obscure: true),
            ),
            Expanded(
              child: SettingsField(controller: _events, label: 'Events', hint: 'push, issues'),
            ),
            LockedButton(
              'Add webhook',
              workspace: widget.workspace,
              repo: widget.repo,
              tone: ButtonTone.primary,
              busy: _busy,
              onPressed: _add,
            ),
          ],
        ),
      ],
    );
  }
}
