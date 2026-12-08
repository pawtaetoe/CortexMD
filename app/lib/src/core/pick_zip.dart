// Picks a Notion export zip with the system's file dialog; null when cancelled.
import 'package:file_picker/file_picker.dart';

Future<String?> pickNotionZip() async {
  final picked = await FilePicker.platform.pickFiles(
    dialogTitle: 'Choose a Notion export',
    type: FileType.custom,
    allowedExtensions: const ['zip'],
  );
  return picked?.files.single.path;
}
