// What the window asks of app-core. The app talks to `RustBackend`; widget tests give the
// shell an in-memory one. Sides are named as app-core's commands take them: `local`,
// `server`, `space:<slug>` or `shared:<root-slug>`.
//
// Each area's calls sit in a `backend_<area>.dart` part: its interface, then `RustBackend`'s
// side of it as a mixin.
import 'dart:convert';
import 'dart:typed_data';

import '../editor/editor_backend.dart';
import '../editor/web_image_source.dart';
import '../rust/api/agents.dart';
import '../rust/api/app.dart';
import '../rust/api/diagram.dart' as rust_diagram;
import '../rust/api/files.dart';
import '../rust/api/files.dart' as rust_files show clipboardImage, pdfFirstPage;
import '../rust/api/import.dart';
import '../rust/api/review.dart';
import '../rust/api/review.dart' as rust_review show reviewThreads;
import '../rust/api/saved_views.dart';
import '../rust/api/saved_views.dart' as rust_views show propertyNameProblem;
import '../rust/api/math.dart' as rust_math;
import '../rust/api/page.dart';
import '../rust/api/page.dart' as rust_page show docOf, markdownOf, pageMarkdown, setProperties;
import '../rust/api/page_links.dart';
import '../rust/api/page_links.dart' as rust_links show embedsPage;
import '../rust/api/settings.dart';
import '../rust/api/share.dart';
import '../rust/api/sharing.dart';
import '../rust/api/spaces.dart';
import '../rust/api/tasks.dart';
import '../rust/api/tree.dart';
import '../rust/api/vaults.dart';
import '../rust/api/views.dart';
import 'device_store.dart';
import 'github_calls.dart';
import 'people_calls.dart';
import 'repo_admin_calls.dart';
import 'spell_calls.dart';
import 'update_calls.dart';

part 'backend_editor.dart';
part 'backend_pages.dart';
part 'backend_planning.dart';
part 'backend_server.dart';
part 'backend_session.dart';
part 'backend_spaces.dart';

abstract interface class Backend
    implements
        EditorBackend,
        PagesBackend,
        ServerBackend,
        PlanningBackend,
        SpacesBackend,
        SessionBackend {
  // What the window keeps on this device.
  DeviceStore get device;

  // The GitHub Work tier, the repository admin screens, and people and join links.
  GitHubCalls get github;

  RepoAdminCalls get repoAdmin;

  PeopleCalls get people;

  // Spell checking with the device's dictionaries or its own checker.
  SpellCalls get spell;

  // Desktop updates: check, download and install.
  UpdateCalls get updates;
}

// app-core through flutter_rust_bridge.
class RustBackend
    with _RustPages, _RustServer, _RustPlanning, _RustSpaces, _RustSession, _RustEditor
    implements Backend {
  RustBackend(this._app, this.device, this.spell)
    : github = RustGitHubCalls(_app),
      repoAdmin = RustRepoAdminCalls(_app),
      people = RustPeopleCalls(_app),
      updates = RustUpdateCalls(_app);

  @override
  final CortexApp _app;

  @override
  final DeviceStore device;

  @override
  final GitHubCalls github;

  @override
  final RepoAdminCalls repoAdmin;

  @override
  final PeopleCalls people;

  @override
  final SpellCalls spell;

  @override
  final UpdateCalls updates;
}

// Words for a failed call: app-core's own, else a plain fallback.
String failureWords(Object error) =>
    error is BridgeError ? error.message : 'Something went wrong. Try again.';

// Whether `error` is GitHub being out of reach.
bool isOffline(Object error) => error is BridgeError && error.code == 'SERVER_OFFLINE';
