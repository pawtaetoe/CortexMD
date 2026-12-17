// The iOS app on a Simulator, run by CI's ios-build job, as there's no local Mac:
// - It starts over app-core and opens a vault.
// - The GitHub token is kept in the Keychain and read back at the next launch.
// - The Admin gate's check reaches local_auth and says why it can't ask.
// The Simulator build is signed to run locally, without the App Group, so shares aren't
// tested here. Every test skips off iOS, as the Keychain one would touch a desktop keyring.
import 'dart:io';

import 'package:cortexmd/src/core/github_calls.dart';
import 'package:cortexmd/src/core/presence.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:local_auth/local_auth.dart';

import 'support/real_app.dart';

final _offIos = !Platform.isIOS;
// Looks like a token to app-core; GitHub refuses it, which only leaves the login unknown.
const _token = 'ghp_cortexmdKeychainSmokeTest0000000000';
// integration_test gives tests no timeout, so a stuck one held CI until the job's cap; this
// fails it by name instead, within the CI step's own limit.
const _timeout = Timeout(Duration(minutes: 5));

// The token's state once it's `want`, as a launch reads the Keychain in the background;
// the last state seen after 30 s.
Future<String> _settledToken(WidgetTester tester, GitHubCalls github, String want) async {
  final deadline = DateTime.now().add(const Duration(seconds: 30));
  while (true) {
    final token = (await github.settings()).token;
    if (token == want || DateTime.now().isAfter(deadline)) return token;
    await tester.pump(const Duration(milliseconds: 200));
  }
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the app starts and opens its vault', skip: _offIos, timeout: _timeout, (
    tester,
  ) async {
    await startRealApp(tester, throwawayHome());
    expect(find.byType(Shell), findsOneWidget);
  });

  testWidgets(
    'the GitHub token is kept in the Keychain for the next launch',
    skip: _offIos,
    timeout: _timeout,
    (tester) async {
      final first = await startRealApp(tester, throwawayHome(), credentialStore: true);
      // A run before on this Simulator may have left one.
      await first.backend.github.removeToken();
      expect((await first.backend.github.setToken(_token)).token, 'saved');

      // Another home and data folder: only the Keychain carries the token over.
      final next = await startRealApp(tester, throwawayHome(), credentialStore: true);
      expect(await _settledToken(tester, next.backend.github, 'saved'), 'saved');

      expect((await next.backend.github.removeToken()).token, 'none');
    },
  );

  // A fresh Simulator has no passcode and no Face ID enrolled, so the check can't ask.
  testWidgets('the Admin gate says why it can’t check it’s you', skip: _offIos, timeout: _timeout, (
    tester,
  ) async {
    final auth = LocalAuthentication();
    if (await auth.isDeviceSupported()) {
      markTestSkipped('This Simulator has a passcode, so the check would wait on a prompt.');
      return;
    }
    await expectLater(
      confirmPresenceOnPhone(auth: auth),
      throwsA(
        isA<PresenceUnavailable>().having(
          (error) => error.message,
          'message',
          'Set a screen lock on this phone first, then unlock to manage repositories.',
        ),
      ),
    );
  });
}
