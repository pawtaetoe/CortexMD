// What unfolds under an admin row (docs/04 §5): a ruleset's conditions and rules in words,
// and a webhook's newest deliveries with Redeliver.
import 'dart:convert';

import 'package:flutter/material.dart';

import '../../rust/api/github_admin.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'admin_view.dart';
import 'lock_parts.dart';

// An inset under the row it belongs to.
class _Unfolded extends StatelessWidget {
  const _Unfolded({required this.label, required this.children});

  final String label;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      container: true,
      label: label,
      child: Container(
        margin: const EdgeInsets.only(bottom: Space.md),
        padding: const EdgeInsets.all(Space.md),
        decoration: BoxDecoration(
          color: palette.codeFill,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
      ),
    );
  }
}

class _Caption extends StatelessWidget {
  const _Caption(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: Space.xs),
    child: Text(
      words,
      style: TextStyle(
        fontSize: Font.small,
        fontWeight: FontWeight.w600,
        color: Palette.of(context).muted,
      ),
    ),
  );
}

// GitHub's ref patterns in words: `~DEFAULT_BRANCH` is the default branch, `refs/heads/x` is x.
String _refName(String pattern, String target) => switch (pattern) {
  '~DEFAULT_BRANCH' => 'the default branch',
  '~ALL' => target == 'tag' ? 'every tag' : 'every branch',
  _ => pattern.replaceFirst(RegExp('^refs/(heads|tags)/'), ''),
};

// Rule types as GitHub's settings page words them; others from their type.
const _ruleNames = {
  'creation': 'Restrict creation',
  'update': 'Restrict updates',
  'deletion': 'Block deletion',
  'non_fast_forward': 'Block force pushes',
  'required_linear_history': 'Require a linear history',
  'required_signatures': 'Require signed commits',
  'required_deployments': 'Require deployments to succeed',
  'pull_request': 'Require a pull request before merging',
  'required_status_checks': 'Require status checks to pass',
  'merge_queue': 'Require a merge queue',
};

String _sentence(String snake) {
  final words = snake.replaceAll('_', ' ');
  return words.isEmpty ? words : '${words[0].toUpperCase()}${words.substring(1)}';
}

// What a ruleset covers, as lines; null when its conditions aren't ref names.
List<String>? _appliesTo(String conditions, String target) {
  final Object? read;
  try {
    read = jsonDecode(conditions);
  } on FormatException {
    return null;
  }
  if (read is! Map || read.keys.any((key) => key != 'ref_name')) return null;
  final refs = read['ref_name'];
  if (refs is! Map) return null;
  List<String> names(Object? list) => [
    if (list is List)
      for (final each in list) _refName('$each', target),
  ];
  final include = names(refs['include']);
  final exclude = names(refs['exclude']);
  return [
    if (include.isEmpty) 'Nothing yet' else include.join(', '),
    if (exclude.isNotEmpty) 'Except ${exclude.join(', ')}',
  ];
}

class RulesetDetail extends StatefulWidget {
  const RulesetDetail({super.key, required this.workspace, required this.repo, required this.id});

  final Workspace workspace;
  final String repo;
  final int id;

  @override
  State<RulesetDetail> createState() => _RulesetDetailState();
}

class _RulesetDetailState extends State<RulesetDetail> with Loads<RulesetDetail, RulesetView> {
  @override
  Future<RulesetView> load() => widget.workspace.backend.repoAdmin.ruleset(widget.repo, widget.id);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final view = loaded;
    final mono = TextStyle(
      fontSize: Font.small,
      height: 1.5,
      fontFamily: Font.mono,
      fontFamilyFallback: Font.monoFallback,
      color: palette.text,
    );
    final body = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    if (view == null) return _Unfolded(label: 'Rules', children: loadState(context));
    final target = view.ruleset.target ?? 'branch';
    final applies = _appliesTo(view.conditions, target);
    final Object? rules = jsonDecode(view.rules);
    return _Unfolded(
      label: 'Rules of ${view.ruleset.name}',
      children: [
        const _Caption('Applies to'),
        if (applies != null)
          for (final line in applies) Text(line, style: body)
        else
          SelectableText(view.conditions, style: mono),
        const SizedBox(height: Space.md),
        const _Caption('Rules'),
        if (rules is! List || rules.isEmpty)
          Text('This ruleset has no rules.', style: body.copyWith(color: palette.muted))
        else
          for (final rule in rules.whereType<Map<String, Object?>>())
            Padding(
              padding: const EdgeInsets.only(bottom: Space.sm),
              child: _RuleLine(rule: rule, body: body),
            ),
      ],
    );
  }
}

// A rule's name, then its settings: plain ones as "Setting: value", nested ones counted.
class _RuleLine extends StatelessWidget {
  const _RuleLine({required this.rule, required this.body});

  final Map<String, Object?> rule;
  final TextStyle body;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final type = '${rule['type'] ?? ''}';
    final parameters = rule['parameters'];
    final settings = parameters is Map ? parameters : const {};
    String value(Object? each) => switch (each) {
      true => 'Yes',
      false => 'No',
      final List<Object?> list when list.isEmpty => 'None',
      _ => '$each',
    };
    bool plain(Object? each) => each is! Map && (each is! List || each.every((one) => one is! Map));
    final nested = settings.values.where((each) => !plain(each)).length;
    final quiet = body.copyWith(color: palette.muted, fontSize: Font.small);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          _ruleNames[type] ?? _sentence(type),
          style: body.copyWith(fontWeight: FontWeight.w500),
        ),
        for (final MapEntry(:key, value: setting) in settings.entries)
          if (plain(setting))
            Padding(
              padding: const EdgeInsets.only(left: Space.md),
              child: Text('${_sentence('$key')}: ${value(setting)}', style: quiet),
            ),
        // Settings with parts of their own aren't spelled out here; they are only counted.
        if (nested > 0)
          Padding(
            padding: const EdgeInsets.only(left: Space.md),
            child: Text('Other settings: $nested', style: quiet),
          ),
      ],
    );
  }
}

// A delivery's time as the reader's locale writes it.
String _when(BuildContext context, String iso) {
  final parsed = DateTime.tryParse(iso)?.toLocal();
  if (parsed == null) return iso;
  final words = MaterialLocalizations.of(context);
  return '${words.formatMediumDate(parsed)}, ${words.formatTimeOfDay(TimeOfDay.fromDateTime(parsed))}';
}

class HookDeliveries extends StatefulWidget {
  const HookDeliveries({
    super.key,
    required this.workspace,
    required this.repo,
    required this.hook,
  });

  final Workspace workspace;
  final String repo;
  final RepoHook hook;

  @override
  State<HookDeliveries> createState() => _HookDeliveriesState();
}

class _HookDeliveriesState extends State<HookDeliveries>
    with Loads<HookDeliveries, List<HookDelivery>> {
  // The delivery being sent again, by id.
  int? _sending;

  @override
  Future<List<HookDelivery>> load() =>
      widget.workspace.backend.repoAdmin.deliveries(widget.repo, widget.hook.id);

  Future<void> _redeliver(HookDelivery delivery) async {
    setState(() => _sending = delivery.id);
    final sent = await adminAct(
      widget.workspace,
      () => widget.workspace.backend.repoAdmin.redeliver(widget.repo, widget.hook.id, delivery.id),
      'Sent the ${delivery.event} delivery again.',
    );
    if (!mounted) return;
    setState(() => _sending = null);
    if (sent) await reload();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final deliveries = loaded;
    return _Unfolded(
      label: 'Deliveries to ${widget.hook.url ?? 'the webhook'}',
      children: [
        ...loadState(context),
        if (deliveries != null && deliveries.isEmpty)
          Text(
            'Nothing was delivered yet.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
        if (deliveries != null)
          for (final delivery in deliveries)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: Space.xs),
              child: Row(
                children: [
                  Icon(
                    switch (delivery.statusCode) {
                      final code? when code < 300 => AppIcons.success,
                      _ => AppIcons.error,
                    },
                    size: 16,
                    color: switch (delivery.statusCode) {
                      final code? when code < 300 => palette.ok,
                      _ => palette.error,
                    },
                  ),
                  const SizedBox(width: Space.sm),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          delivery.event,
                          style: TextStyle(fontSize: Font.ui, color: palette.text),
                        ),
                        Text(
                          [
                            delivery.statusCode == null
                                ? 'No answer'
                                : 'Answered ${delivery.statusCode}',
                            _when(context, delivery.deliveredAt),
                            if (delivery.redelivery) 'sent again',
                          ].join(', '),
                          style: TextStyle(fontSize: Font.small, color: palette.muted),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: Space.sm),
                  LockedButton(
                    'Redeliver',
                    workspace: widget.workspace,
                    repo: widget.repo,
                    busy: _sending == delivery.id,
                    onPressed: _sending == null ? () => _redeliver(delivery) : null,
                  ),
                ],
              ),
            ),
      ],
    );
  }
}
