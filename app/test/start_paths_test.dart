import 'package:cortexmd/src/core/start_paths.dart';
import 'package:flutter_test/flutter_test.dart';

// The folders the Tauri app kept its data in, so an update finds everything where it was.
void main() {
  group('Linux', () {
    test('without XDG folders set, under the home folder', () {
      final folders = desktopFolders('linux', {'HOME': '/home/ana'})!;
      expect(folders.data, '/home/ana/.local/share/md.cortex.app');
      expect(folders.cache, '/home/ana/.cache/md.cortex.app');
    });

    test('with XDG folders set, in them', () {
      final folders = desktopFolders('linux', {
        'HOME': '/home/ana',
        'XDG_DATA_HOME': '/data/ana',
        'XDG_CACHE_HOME': '/cache/ana',
      })!;
      expect(folders.data, '/data/ana/md.cortex.app');
      expect(folders.cache, '/cache/ana/md.cortex.app');
    });

    test('relative XDG folders are ignored, as the spec says', () {
      final folders = desktopFolders('linux', {
        'HOME': '/home/ana',
        'XDG_DATA_HOME': 'data',
        'XDG_CACHE_HOME': '',
      })!;
      expect(folders.data, '/home/ana/.local/share/md.cortex.app');
      expect(folders.cache, '/home/ana/.cache/md.cortex.app');
    });

    test('with no home and no XDG folders, none', () {
      expect(desktopFolders('linux', {}), isNull);
    });
  });

  group('Windows', () {
    test('data in the roaming folder, cache in the local one', () {
      final folders = desktopFolders('windows', {
        'APPDATA': r'C:\Users\Ana\AppData\Roaming',
        'LOCALAPPDATA': r'C:\Users\Ana\AppData\Local',
      })!;
      expect(folders.data, r'C:\Users\Ana\AppData\Roaming\md.cortex.app');
      expect(folders.cache, r'C:\Users\Ana\AppData\Local\md.cortex.app');
    });

    test('without the folders set, none', () {
      expect(desktopFolders('windows', {'APPDATA': r'C:\Users\Ana\AppData\Roaming'}), isNull);
    });
  });

  test('macOS keeps them in the Library', () {
    final folders = desktopFolders('macos', {'HOME': '/Users/ana'})!;
    expect(folders.data, '/Users/ana/Library/Application Support/md.cortex.app');
    expect(folders.cache, '/Users/ana/Library/Caches/md.cortex.app');
  });

  test('phones use their own folders', () {
    expect(desktopFolders('android', {'HOME': '/'}), isNull);
    expect(desktopFolders('ios', {'HOME': '/'}), isNull);
  });

  group('The default vault', () {
    test('goes in the home folder on desktop', () {
      expect(vaultParent('linux', data: '/data', home: '/home/ana'), '/home/ana');
      expect(vaultParent('linux', data: '/data'), '/data');
    });

    test('stays private to the app on Android', () {
      expect(vaultParent('android', data: '/data/app', documents: '/docs'), '/data/app');
    });

    test('goes in Documents on iOS, for the Files app, not with the app data', () {
      expect(
        vaultParent('ios', data: '/Library/Application Support', documents: '/Documents'),
        '/Documents',
      );
    });
  });
}
