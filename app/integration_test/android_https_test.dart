// HTTPS from an Android device, where the system's certificate verifier once panicked. Run by
// hand against a real CortexMD server; a made-up code signs nothing in:
// flutter test integration_test/android_https_test.dart -d <device> \
//   --dart-define=CORTEX_SERVER=https://notes.example.com
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/real_app.dart';

const _server = String.fromEnvironment('CORTEX_SERVER');

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets(
    'a made-up code is refused by the server itself',
    skip: _server.isEmpty,
    timeout: const Timeout(Duration(minutes: 2)),
    (tester) async {
      final app = await startRealApp(tester, throwawayHome());
      await expectLater(
        app.backend.people.joinServerWithCode(_server, '00000-00000', 'test'),
        throwsA(
          isA<BridgeError>()
              .having((error) => error.code, 'code', 'NOT_FOUND')
              .having((error) => error.message, 'message', contains('isn’t valid anymore')),
        ),
      );
    },
  );
}
