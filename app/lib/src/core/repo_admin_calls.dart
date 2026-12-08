// What the repository admin screens ask of the GitHub Admin tier (docs/04 §5). Each call
// reaches GitHub at once with the admin token. Secret values and a webhook's secret go in
// once and are never read back or logged.
import '../rust/api/app.dart';
import '../rust/api/github_admin.dart';

abstract interface class RepoAdminCalls {
  // The admin token's state and whether admin calls wait for an unlock (phones only).
  Future<AdminSettings> settings();

  Future<AdminSettings> setToken(String token);

  Future<AdminSettings> removeToken();

  // Unlocks for 5 minutes once `present` says the phone's prompt passed.
  Future<AdminUnlock> unlock({required bool present});

  Future<List<String>> environments(String repo);

  Future<List<SecretName>> secrets(String repo, SecretPlace place);

  Future<void> setSecret(String repo, SecretPlace place, String name, String value);

  Future<void> deleteSecret(String repo, SecretPlace place, String name);

  Future<List<ActionsVariable>> variables(String repo, String? environment);

  Future<void> setVariable(String repo, String? environment, String name, String value);

  Future<void> deleteVariable(String repo, String? environment, String name);

  Future<List<RepoCollaborator>> collaborators(String repo);

  Future<List<RepoInvitation>> invitations(String repo);

  Future<void> invite(String repo, String login, String role);

  Future<void> setRole(String repo, String login, String role);

  Future<void> removeCollaborator(String repo, String login);

  Future<void> cancelInvitation(String repo, int id);

  Future<List<RepoRuleset>> rulesets(String repo);

  // One ruleset with its conditions and rules as GitHub's JSON, laid out to read.
  Future<RulesetView> ruleset(String repo, int id);

  Future<void> setEnforcement(String repo, int id, String enforcement);

  Future<void> protectDefault(
    String repo, {
    required bool requirePullRequest,
    required bool blockForcePush,
  });

  // `page` counts from 1.
  Future<WorkflowRuns> runs(String repo, int page);

  Future<void> rerunFailed(String repo, int id);

  Future<void> cancelRun(String repo, int id);

  Future<List<RepoWorkflow>> workflows(String repo);

  Future<void> dispatch(String repo, int workflowId, String gitRef, List<(String, String)> inputs);

  Future<List<RepoHook>> hooks(String repo);

  Future<void> addHook(String repo, String url, {String? secret, required List<String> events});

  Future<void> deleteHook(String repo, int id);

  Future<void> pingHook(String repo, int id);

  // A webhook's newest deliveries, newest first.
  Future<List<HookDelivery>> deliveries(String repo, int hookId);

  Future<void> redeliver(String repo, int hookId, int deliveryId);

  Future<List<RepoDeployKey>> deployKeys(String repo);

  Future<void> addDeployKey(String repo, String title, String key, {required bool readOnly});

  Future<void> deleteDeployKey(String repo, int id);

  Future<RepoSettingsView> repoSettings(String repo);

  Future<RepoSettingsView> updateRepo(String repo, RepoSettingsChange change);

  Future<void> setTopics(String repo, List<String> topics);

  Future<void> archive(String repo);
}

class RustRepoAdminCalls implements RepoAdminCalls {
  RustRepoAdminCalls(this._app);

  final CortexApp _app;

  @override
  Future<AdminSettings> settings() => _app.githubAdminSettings();

  @override
  Future<AdminSettings> setToken(String token) => _app.githubSetAdminToken(token: token);

  @override
  Future<AdminSettings> removeToken() => _app.githubRemoveAdminToken();

  @override
  Future<AdminUnlock> unlock({required bool present}) => _app.githubAdminUnlock(present: present);

  @override
  Future<List<String>> environments(String repo) => _app.githubAdminEnvironments(repo: repo);

  @override
  Future<List<SecretName>> secrets(String repo, SecretPlace place) =>
      _app.githubAdminSecrets(repo: repo, place: place);

  @override
  Future<void> setSecret(String repo, SecretPlace place, String name, String value) =>
      _app.githubAdminSetSecret(repo: repo, place: place, name: name, value: value);

  @override
  Future<void> deleteSecret(String repo, SecretPlace place, String name) =>
      _app.githubAdminDeleteSecret(repo: repo, place: place, name: name);

  @override
  Future<List<ActionsVariable>> variables(String repo, String? environment) =>
      _app.githubAdminVariables(repo: repo, environment: environment);

  @override
  Future<void> setVariable(String repo, String? environment, String name, String value) =>
      _app.githubAdminSetVariable(repo: repo, environment: environment, name: name, value: value);

  @override
  Future<void> deleteVariable(String repo, String? environment, String name) =>
      _app.githubAdminDeleteVariable(repo: repo, environment: environment, name: name);

  @override
  Future<List<RepoCollaborator>> collaborators(String repo) =>
      _app.githubAdminCollaborators(repo: repo);

  @override
  Future<List<RepoInvitation>> invitations(String repo) => _app.githubAdminInvitations(repo: repo);

  @override
  Future<void> invite(String repo, String login, String role) =>
      _app.githubAdminInvite(repo: repo, login: login, role: role);

  @override
  Future<void> setRole(String repo, String login, String role) =>
      _app.githubAdminSetRole(repo: repo, login: login, role: role);

  @override
  Future<void> removeCollaborator(String repo, String login) =>
      _app.githubAdminRemoveCollaborator(repo: repo, login: login);

  @override
  Future<void> cancelInvitation(String repo, int id) =>
      _app.githubAdminCancelInvitation(repo: repo, id: id);

  @override
  Future<List<RepoRuleset>> rulesets(String repo) => _app.githubAdminRulesets(repo: repo);

  @override
  Future<RulesetView> ruleset(String repo, int id) => _app.githubAdminRuleset(repo: repo, id: id);

  @override
  Future<void> setEnforcement(String repo, int id, String enforcement) =>
      _app.githubAdminSetEnforcement(repo: repo, id: id, enforcement: enforcement);

  @override
  Future<void> protectDefault(
    String repo, {
    required bool requirePullRequest,
    required bool blockForcePush,
  }) => _app.githubAdminProtectDefault(
    repo: repo,
    requirePullRequest: requirePullRequest,
    blockForcePush: blockForcePush,
  );

  @override
  Future<WorkflowRuns> runs(String repo, int page) => _app.githubAdminRuns(repo: repo, page: page);

  @override
  Future<void> rerunFailed(String repo, int id) => _app.githubAdminRerunFailed(repo: repo, id: id);

  @override
  Future<void> cancelRun(String repo, int id) => _app.githubAdminCancelRun(repo: repo, id: id);

  @override
  Future<List<RepoWorkflow>> workflows(String repo) => _app.githubAdminWorkflows(repo: repo);

  @override
  Future<void> dispatch(
    String repo,
    int workflowId,
    String gitRef,
    List<(String, String)> inputs,
  ) => _app.githubAdminDispatch(repo: repo, workflowId: workflowId, gitRef: gitRef, inputs: inputs);

  @override
  Future<List<RepoHook>> hooks(String repo) => _app.githubAdminHooks(repo: repo);

  @override
  Future<void> addHook(String repo, String url, {String? secret, required List<String> events}) =>
      _app.githubAdminAddHook(
        repo: repo,
        url: url,
        contentType: 'json',
        secret: secret,
        events: events,
      );

  @override
  Future<void> deleteHook(String repo, int id) => _app.githubAdminDeleteHook(repo: repo, id: id);

  @override
  Future<void> pingHook(String repo, int id) => _app.githubAdminPingHook(repo: repo, id: id);

  @override
  Future<List<HookDelivery>> deliveries(String repo, int hookId) =>
      _app.githubAdminDeliveries(repo: repo, id: hookId);

  @override
  Future<void> redeliver(String repo, int hookId, int deliveryId) =>
      _app.githubAdminRedeliver(repo: repo, hookId: hookId, deliveryId: deliveryId);

  @override
  Future<List<RepoDeployKey>> deployKeys(String repo) => _app.githubAdminDeployKeys(repo: repo);

  @override
  Future<void> addDeployKey(String repo, String title, String key, {required bool readOnly}) =>
      _app.githubAdminAddDeployKey(repo: repo, title: title, key: key, readOnly: readOnly);

  @override
  Future<void> deleteDeployKey(String repo, int id) =>
      _app.githubAdminDeleteDeployKey(repo: repo, id: id);

  @override
  Future<RepoSettingsView> repoSettings(String repo) => _app.githubAdminRepoSettings(repo: repo);

  @override
  Future<RepoSettingsView> updateRepo(String repo, RepoSettingsChange change) =>
      _app.githubAdminUpdateRepo(repo: repo, change: change);

  @override
  Future<void> setTopics(String repo, List<String> topics) =>
      _app.githubAdminSetTopics(repo: repo, topics: topics);

  @override
  Future<void> archive(String repo) => _app.githubAdminArchive(repo: repo);
}
