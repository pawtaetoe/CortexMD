// The Admin gate's check on iOS (core/presence.dart) needs Face ID's reason in the Runner's
// Info.plist: without it iOS won't use Face ID and tells the person the app isn't set up
// for it. No local Mac runs the app, so this keeps the key from being dropped unnoticed.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the iOS app says why it asks for Face ID', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    final reason = RegExp(r'<key>NSFaceIDUsageDescription</key>\s*<string>([^<]*)</string>')
        .firstMatch(plist);
    expect(reason, isNotNull);
    expect(reason!.group(1)!.trim(), isNotEmpty);
  });
}
