// `cortexmd://` invite and sign-in links the OS opens CortexMD with (docs/06 §3): from the
// command line at launch, from a later launch the platform runner hands to this one (Linux,
// Windows), or from an intent (Android). They wait until app-core has started.
import 'package:flutter/services.dart';

const linkScheme = 'cortexmd://';
const _channel = MethodChannel('cortexmd/links');

class OsLinks {
  // Listens to the platform runner; `args` is what CortexMD was started with.
  OsLinks(List<String> args) {
    _waiting.addAll(args.where(_isLink));
    _channel.setMethodCallHandler(_heard);
  }

  final _waiting = <String>[];
  void Function(String link)? _deliver;

  // Android keeps the link the app was opened with until asked; elsewhere there is none.
  Future<void> askForLaunchLink() async {
    try {
      final link = await _channel.invokeMethod<String>('launchLink');
      if (link != null) _arrived(link);
    } on MissingPluginException {
      // Desktop runners only send links.
    }
  }

  // From now on each link goes to `deliver`, those that came first included.
  void deliverTo(void Function(String link) deliver) {
    _deliver = deliver;
    final waiting = List.of(_waiting);
    _waiting.clear();
    waiting.forEach(deliver);
  }

  Future<void> _heard(MethodCall call) async {
    final link = call.arguments;
    if (call.method == 'open' && link is String) _arrived(link);
  }

  void _arrived(String link) {
    if (!_isLink(link)) return;
    final deliver = _deliver;
    deliver == null ? _waiting.add(link) : deliver(link);
  }

  static bool _isLink(String text) => text.startsWith(linkScheme);
}
