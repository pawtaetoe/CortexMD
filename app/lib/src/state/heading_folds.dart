// Each page's folded H1–H3 sections (docs/03 §3), by their headings' keys, kept per vault
// on the device like the React app's `cortexmd.folds`, so the page's file never changes.
import '../core/device_store.dart';
import 'kept_per_page.dart';

class HeadingFolds extends KeptPerPage<List<String>> {
  HeadingFolds(DeviceStore store)
    : super(
        store,
        'folds',
        none: const [],
        encode: (keys) => keys,
        decode: (kept) => kept is List && kept.isNotEmpty ? [...kept.whereType<String>()] : null,
      );

  // No folds drop the page, as lists compare by identity.
  @override
  void set(String path, List<String> value) => super.set(path, value.isEmpty ? none : value);
}
