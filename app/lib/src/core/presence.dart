// The phone's own check that its owner is holding it (docs/04 §5, Unlock Gate): a
// fingerprint or face, or the screen lock's PIN, pattern or password, before the repository
// admin screens unlock. Desktop has no gate, so it never asks.
import 'package:flutter/services.dart';
import 'package:local_auth/local_auth.dart';

// Why the phone can't ask, in words for the admin screen.
class PresenceUnavailable implements Exception {
  const PresenceUnavailable(this.message);

  final String message;

  @override
  String toString() => message;
}

// True once the person passed the prompt; false when they cancelled or failed it.
Future<bool> confirmPresenceOnPhone({LocalAuthentication? auth}) async {
  final check = auth ?? LocalAuthentication();
  if (!await check.isDeviceSupported()) {
    throw const PresenceUnavailable(
      'Set a screen lock on this phone first, then unlock to manage repositories.',
    );
  }
  try {
    return await check.authenticate(
      localizedReason: 'Confirm it’s you to manage repositories.',
      // A fingerprint, a face or the screen lock, whichever the phone offers.
      biometricOnly: false,
      persistAcrossBackgrounding: true,
    );
  } on LocalAuthException catch (error) {
    if (error.code == LocalAuthExceptionCode.userCanceled ||
        error.code == LocalAuthExceptionCode.systemCanceled ||
        error.code == LocalAuthExceptionCode.timeout) {
      return false;
    }
    throw PresenceUnavailable(_words(error.code));
  } on PlatformException {
    throw const PresenceUnavailable('This phone couldn’t check it’s you. Try again.');
  }
}

String _words(LocalAuthExceptionCode code) => switch (code) {
  LocalAuthExceptionCode.noCredentialsSet || LocalAuthExceptionCode.noBiometricsEnrolled =>
    'Set a screen lock on this phone first, then unlock to manage repositories.',
  LocalAuthExceptionCode.temporaryLockout || LocalAuthExceptionCode.biometricLockout =>
    'Too many tries. Unlock the phone with its screen lock, then try again.',
  _ => 'This phone couldn’t check it’s you. Try again.',
};
