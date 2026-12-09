import 'dart:io';

import 'package:cortexmd/src/core/link_handler.dart';
import 'package:cortexmd/src/core/os_links.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _join = 'cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code=ABC123';

// What the platform runner sends when a later launch or an intent brings a link.
Future<void> _runnerSends(String method, Object? argument) async {
  final message = const StandardMethodCodec().encodeMethodCall(MethodCall(method, argument));
  await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.handlePlatformMessage(
    'cortexmd/links',
    message,
    (_) {},
  );
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('links from the OS', () {
    test('a link CortexMD was started with waits until app-core has started', () {
      final links = OsLinks(['--verbose', _join]);
      final heard = <String>[];
      links.deliverTo(heard.add);
      expect(heard, [_join]);
    });

    test('started with no link, nothing is delivered', () {
      final heard = <String>[];
      OsLinks(['--verbose']).deliverTo(heard.add);
      expect(heard, isEmpty);
    });

    test('a link from a later launch goes to the running app', () async {
      final heard = <String>[];
      OsLinks([]).deliverTo(heard.add);
      await _runnerSends('open', _join);
      expect(heard, [_join]);
    });

    test('a link arriving before app-core has started waits for it', () async {
      final links = OsLinks([]);
      await _runnerSends('open', _join);
      final heard = <String>[];
      links.deliverTo(heard.add);
      expect(heard, [_join]);
    });

    test('anything but a cortexmd:// link is ignored', () async {
      final heard = <String>[];
      OsLinks(['https://example.com']).deliverTo(heard.add);
      await _runnerSends('open', 'https://example.com');
      await _runnerSends('open', 42);
      await _runnerSends('close', _join);
      expect(heard, isEmpty);
    });
  });

  group('the Linux link handler', () {
    late Directory home;
    late List<String> ran;
    Future<void> run(String tool, List<String> args) async => ran.add('$tool ${args.join(' ')}');

    setUp(() {
      home = Directory.systemTemp.createTempSync('cortexmd-links-');
      ran = [];
    });
    tearDown(() => home.deleteSync(recursive: true));

    File entry() => File('${home.path}/.local/share/applications/cortexmd-handler.desktop');

    test('writes the desktop entry and makes it the default', () async {
      await registerLinkHandler({'HOME': home.path}, '/opt/CortexMD/cortexmd', run: run);
      expect(entry().readAsStringSync(), contains('Exec="/opt/CortexMD/cortexmd" %u\n'));
      expect(entry().readAsStringSync(), contains('MimeType=x-scheme-handler/cortexmd;\n'));
      expect(ran, [
        'update-desktop-database ${home.path}/.local/share/applications',
        'xdg-mime default cortexmd-handler.desktop x-scheme-handler/cortexmd',
      ]);
    });

    test('an AppImage registers itself, not its mounted copy', () async {
      await registerLinkHandler(
        {'HOME': home.path, 'APPIMAGE': '/home/ana/CortexMD.AppImage'},
        '/tmp/.mount_abc/cortexmd',
        run: run,
      );
      expect(entry().readAsStringSync(), contains('Exec="/home/ana/CortexMD.AppImage" %u\n'));
    });

    test('an entry already right is left alone', () async {
      await registerLinkHandler({'HOME': home.path}, '/opt/CortexMD/cortexmd', run: run);
      ran.clear();
      await registerLinkHandler({'HOME': home.path}, '/opt/CortexMD/cortexmd', run: run);
      expect(ran, isEmpty);
    });

    test('the Tauri app’s entry is replaced', () async {
      entry().parent.createSync(recursive: true);
      entry().writeAsStringSync('[Desktop Entry]\nExec="/old/cortexmd.AppImage" %u\n');
      await registerLinkHandler({'HOME': home.path}, '/opt/CortexMD/cortexmd', run: run);
      expect(entry().readAsStringSync(), contains('Exec="/opt/CortexMD/cortexmd" %u\n'));
      expect(ran, hasLength(2));
    });

    test('a percent sign is escaped and a quote refused', () {
      expect(handlerEntry('/opt/100%/cortexmd'), contains('Exec="/opt/100%%/cortexmd" %u'));
      expect(handlerEntry('/opt/"x"/cortexmd'), isNull);
      expect(handlerEntry(r'/opt/$HOME/cortexmd'), isNull);
    });

    test('with no home, nothing is written', () async {
      await registerLinkHandler({}, '/opt/CortexMD/cortexmd', run: run);
      expect(ran, isEmpty);
    });
  });
}
