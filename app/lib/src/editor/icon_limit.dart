// The size limit for icon (ICO) and cursor files, far below that of other pictures. Flutter
// draws one by its bytes, whatever the file is called.

// Flutter scales icons down reliably only up to this size. Real ones are 256 a side.
const maxIconPixels = 4096 * 4096;

// Whether a file starting with `head` is an icon or a cursor, as Flutter tells one.
bool isIcon(List<int> head) => switch (head) {
  [0, 0, 1 || 2, 0, ...] => true,
  _ => false,
};
