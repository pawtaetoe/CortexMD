import 'dart:io';

// What this device is called until the user names it.
String hostName() {
  try {
    return Platform.localHostname;
  } on Object {
    return 'This computer';
  }
}
