// Updates for widget tests: `offer` is what a check finds, and each call fails with
// `failure` when one is set for it.
import 'dart:async';

import 'package:cortexmd/src/core/update_calls.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/updates.dart';

class FakeUpdateCalls implements UpdateCalls {
  UpdateOffer? offer;
  BridgeError? checkFailure;
  BridgeError? downloadFailure;
  BridgeError? installFailure;
  // Holds downloads until completed, to see what shows meanwhile.
  Completer<void>? downloadGate;
  var checks = 0;
  var downloads = 0;
  var installs = 0;

  @override
  Future<UpdateOffer?> check() async {
    checks++;
    if (checkFailure case final failure?) throw failure;
    return offer;
  }

  @override
  Future<void> download() async {
    downloads++;
    await downloadGate?.future;
    if (downloadFailure case final failure?) throw failure;
  }

  @override
  Future<void> install() async {
    installs++;
    if (installFailure case final failure?) throw failure;
  }
}
