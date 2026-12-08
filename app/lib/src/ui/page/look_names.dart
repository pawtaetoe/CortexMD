// The words for the notes' width, font and text size, the same in Settings and a page's ⋯
// menu (the React app's noteWidth.js and noteFont.js): a short name for the strip and what
// screen readers say.
import '../../state/appearance.dart';

String widthName(PageWidth width) => switch (width) {
  PageWidth.small => 'S',
  PageWidth.medium => 'M',
  PageWidth.large => 'L',
};

String widthSpoken(PageWidth width) => switch (width) {
  PageWidth.small => 'Small width',
  PageWidth.medium => 'Medium width',
  PageWidth.large => 'Large width',
};

String fontName(NoteFont font) => switch (font) {
  NoteFont.sans => 'Sans',
  NoteFont.serif => 'Serif',
  NoteFont.mono => 'Mono',
};

String fontSpoken(NoteFont font) => '${fontName(font)} font';

String sizeName(TextSize size) => switch (size) {
  TextSize.small => 'S',
  TextSize.medium => 'M',
  TextSize.large => 'L',
};

String sizeSpoken(TextSize size) => switch (size) {
  TextSize.small => 'Small text',
  TextSize.medium => 'Medium text',
  TextSize.large => 'Large text',
};
