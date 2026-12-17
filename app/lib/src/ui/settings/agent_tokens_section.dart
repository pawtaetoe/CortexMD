part of 'server_settings.dart';

class AgentTokensSection extends StatefulWidget {
  const AgentTokensSection({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<AgentTokensSection> createState() => _AgentTokensSectionState();
}

class _AgentTokensSectionState extends State<AgentTokensSection>
    with Loads<AgentTokensSection, List<AgentTokenEntry>> {
  final _name = TextEditingController();
  // The token just made, shown once until Done; never kept beyond this view.
  NewAgentToken? _made;
  var _creating = false;
  String? _revoking;
  String? _createFailure;

  @override
  Future<List<AgentTokenEntry>> load() => widget.workspace.backend.agentTokens();

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (name.isEmpty) {
      setState(() => _createFailure = 'Name the token first, such as the agent that will use it.');
      return;
    }
    setState(() {
      _creating = true;
      _createFailure = null;
    });
    try {
      final made = await widget.workspace.backend.createAgentToken(name);
      _name.clear();
      if (mounted) setState(() => _made = made);
      await reload();
    } on Object catch (error) {
      if (mounted) setState(() => _createFailure = failureWords(error));
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  Future<void> _revoke(AgentTokenEntry token) async {
    final sure = await confirm(
      context,
      title: 'Revoke ${token.name}?',
      body: 'Agents using this token lose access at once.',
      action: 'Revoke',
    );
    if (!sure || !mounted) return;
    setState(() => _revoking = token.id);
    try {
      await widget.workspace.backend.revokeAgentToken(token.id);
      widget.workspace.notices.say('Revoked ${token.name}.');
      await reload();
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t revoke ${token.name}. ${failureWords(error)}');
    } finally {
      if (mounted) setState(() => _revoking = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tokens = loaded;
    final made = _made;
    return SettingsSection(
      title: 'Agent tokens',
      note: 'Tokens let AI agents read and write your Synced pages through the server.',
      children: [
        if (made != null) _MadeToken(made: made, onDone: () => setState(() => _made = null)),
        ...loadState(context),
        if (tokens != null && tokens.isEmpty)
          Text(
            'No agent tokens yet.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
        if (tokens != null)
          for (final token in tokens)
            SettingsRow(
              label: token.name,
              detail:
                  'Created ${dateOf(context, token.createdAt)}'
                  '${token.lastUsedAt != null ? ', last used ${dateOf(context, token.lastUsedAt!)}' : ', never used'}',
              child: LabelButton(
                'Revoke…',
                busy: _revoking == token.id,
                onPressed: () => _revoke(token),
              ),
            ),
        const SizedBox(height: Space.md),
        Row(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            Expanded(
              child: SettingsField(
                controller: _name,
                label: 'New token’s name',
                hint: 'Research agent',
                onSubmitted: (_) => _create(),
              ),
            ),
            const SizedBox(width: Space.sm),
            LabelButton(
              'Create token',
              tone: ButtonTone.primary,
              busy: _creating,
              onPressed: _create,
            ),
          ],
        ),
        if (_createFailure != null) FailureLine(_createFailure!),
      ],
    );
  }
}

class _MadeToken extends StatelessWidget {
  const _MadeToken({required this.made, required this.onDone});

  final NewAgentToken made;
  final VoidCallback onDone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: Space.md),
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.accent),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            liveRegion: true,
            child: Text(
              'Copy ${made.name}’s token now. It won’t show again.',
              style: TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text),
            ),
          ),
          const SizedBox(height: Space.sm),
          SelectableText(
            made.token,
            style: TextStyle(
              fontFamily: Font.mono,
              fontFamilyFallback: Font.monoFallback,
              fontSize: Font.ui,
              color: palette.text,
            ),
          ),
          const SizedBox(height: Space.md),
          Row(
            children: [
              LabelButton(
                'Copy token',
                tone: ButtonTone.primary,
                onPressed: () async {
                  await Clipboard.setData(ClipboardData(text: made.token));
                  if (context.mounted) {
                    SemanticsService.sendAnnouncement(
                      View.of(context),
                      'Token copied',
                      Directionality.of(context),
                    );
                  }
                },
              ),
              const SizedBox(width: Space.sm),
              LabelButton('Done', onPressed: onDone),
            ],
          ),
        ],
      ),
    );
  }
}
