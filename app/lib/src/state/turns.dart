// Runs changes one after another; a failed one doesn't stop the next.
class Turns {
  Future<void> _last = Future.value();

  Future<T> run<T>(Future<T> Function() change) {
    final done = _last.then((_) => change());
    _last = done.then((_) {}, onError: (_) {});
    return done;
  }
}
