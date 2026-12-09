// Picks a folder to open as a vault with the system's folder dialog; null when cancelled.
import 'package:file_picker/file_picker.dart';

Future<String?> pickVaultFolder() =>
    FilePicker.platform.getDirectoryPath(dialogTitle: 'Choose a folder for your vault');
