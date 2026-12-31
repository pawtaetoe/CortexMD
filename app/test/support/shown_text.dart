// What can be read of a text on the screen, in the app's own font.
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

export 'app_fonts.dart';

// Found off the screen too.
RenderParagraph paragraphOf(WidgetTester tester, Finder text) => tester.renderObject(
  find
      .descendant(
        of: text,
        matching: find.byType(RichText, skipOffstage: false),
        skipOffstage: false,
      )
      .first,
);

// How many of a one-line text's letters show, all of them when none is cut.
int shownLetters(RenderParagraph text) {
  final whole = text.text.toPlainText().length;
  if (!text.didExceedMaxLines) return whole;
  final end = text.getPositionForOffset(Offset(text.size.width - 1, text.size.height - 1));
  // The ellipsis takes the last one's place.
  return end.offset - 1;
}
