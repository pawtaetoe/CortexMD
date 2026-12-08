// The phone's unlock prompt: passing it unlocks, a cancel is a plain no, and a phone that
// can't ask says why in words.
import 'package:cortexmd/src/core/presence.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:local_auth/local_auth.dart';

// The OS prompt, answering as told; what it was asked is kept.
class _FakeAuth extends LocalAuthentication {
  _FakeAuth({this.supported = true, this.passed = true, this.error});

  final bool supported;
  final bool passed;
  final Object? error;
  String? reason;
  bool? biometricOnly;

  @override
  Future<bool> isDeviceSupported() async => supported;

  @override
  Future<bool> authenticate({
    required String localizedReason,
    Iterable<Object?> authMessages = const [],
    bool biometricOnly = false,
    bool sensitiveTransaction = true,
    bool persistAcrossBackgrounding = false,
  }) async {
    reason = localizedReason;
    this.biometricOnly = biometricOnly;
    if (error case final error?) throw error;
    return passed;
  }
}

Future<String> _refusal(_FakeAuth auth) async {
  try {
    await confirmPresenceOnPhone(auth: auth);
  } on PresenceUnavailable catch (error) {
    return error.message;
  }
  fail('The prompt should have been refused.');
}

void main() {
  test(
    'passing the prompt confirms, and the screen lock counts as well as a fingerprint',
    () async {
      final auth = _FakeAuth();
      expect(await confirmPresenceOnPhone(auth: auth), isTrue);
      expect(auth.reason, 'Confirm it’s you to manage repositories.');
      expect(auth.biometricOnly, isFalse);
    },
  );

  test('a failed or cancelled prompt is a plain no', () async {
    expect(await confirmPresenceOnPhone(auth: _FakeAuth(passed: false)), isFalse);
    for (final code in [
      LocalAuthExceptionCode.userCanceled,
      LocalAuthExceptionCode.systemCanceled,
      LocalAuthExceptionCode.timeout,
    ]) {
      final auth = _FakeAuth(error: LocalAuthException(code: code));
      expect(await confirmPresenceOnPhone(auth: auth), isFalse, reason: code.name);
    }
  });

  test('a phone without a screen lock, or locked out, says what to do', () async {
    const noLock = 'Set a screen lock on this phone first, then unlock to manage repositories.';
    expect(await _refusal(_FakeAuth(supported: false)), noLock);
    expect(
      await _refusal(
        _FakeAuth(error: const LocalAuthException(code: LocalAuthExceptionCode.noCredentialsSet)),
      ),
      noLock,
    );
    expect(
      await _refusal(
        _FakeAuth(error: const LocalAuthException(code: LocalAuthExceptionCode.biometricLockout)),
      ),
      'Too many tries. Unlock the phone with its screen lock, then try again.',
    );
    expect(
      await _refusal(_FakeAuth(error: PlatformException(code: 'no_activity'))),
      'This phone couldn’t check it’s you. Try again.',
    );
  });
}
