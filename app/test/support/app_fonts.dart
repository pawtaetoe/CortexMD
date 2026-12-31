// The app's own fonts for a widget test: the test font's letters are far wider than any real
// one's.
import 'dart:io';

import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/services.dart';

const _faces = {
  Font.family: [
    'AtkinsonHyperlegibleNext-Regular',
    'AtkinsonHyperlegibleNext-Italic',
    'AtkinsonHyperlegibleNext-SemiBold',
    'AtkinsonHyperlegibleNext-Bold',
  ],
  Font.mono: ['AtkinsonHyperlegibleMono-Regular', 'AtkinsonHyperlegibleMono-Bold'],
  'Inter': ['Inter-Regular', 'Inter-Medium', 'Inter-SemiBold'],
};

Future<void> loadAppFonts() async {
  for (final MapEntry(key: family, value: faces) in _faces.entries) {
    final loader = FontLoader(family);
    for (final face in faces) {
      loader.addFont(File('fonts/$face.ttf').readAsBytes().then(ByteData.sublistView));
    }
    await loader.load();
  }
}
