// One round of an SVG's dashes and gaps, which repeats along a line.
class SvgDashRound {
  SvgDashRound(List<double> dashes) : _ends = _endsOf(dashes);

  // How many mean dashes from the origin a line may lie, so adding a dash still moves along it.
  static const _maxReach = 1e9;
  // What adding up a line's dashes may be off by, for each unit of its reach.
  static const _rounding = 1e-9;

  // Where each dash and gap ends, or null when one is negative and none ever would.
  final List<double>? _ends;

  static List<double>? _endsOf(List<double> dashes) {
    var end = 0.0;
    return dashes.any((each) => each < 0) ? null : [for (final each in dashes) end += each];
  }

  // The most dashes and gaps a line is cut into, or infinity when they never end.
  double piecesAlong(double length, {required double reach}) {
    if (length == 0) return 0;
    final ends = _ends;
    if (ends == null || !(reach * ends.length <= _maxReach * ends.last)) return double.infinity;
    final left = length % ends.last;
    final rounds = ((length - left) / ends.last).roundToDouble();
    final whole = _endingBy(left + reach * _rounding);
    final cutShort = whole < ends.length && left > (whole == 0 ? 0 : ends[whole - 1]);
    return rounds * ends.length + whole + (cutShort ? 1 : 0);
  }

  // A search by halves, as every shape may share one long round.
  int _endingBy(double length) {
    var low = 0;
    var high = _ends!.length;
    while (low < high) {
      final middle = (low + high) ~/ 2;
      if (_ends[middle] <= length) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    return low;
  }
}
