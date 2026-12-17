// What moves in a list after a change (docs/03 §4, FLIP Moves): which items slide and from
// how far, which are new to their list, and that the first showing and a repeat move nothing.
import 'package:cortexmd/src/ui/kit/list_motion.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('ListMotion', () {
    test('the first showing moves nothing', () {
      final motion = ListMotion(extentOf: (_) => 10)
        ..update({
          'a': ['x', 'y'],
        });
      expect(motion.of('a', 'x'), isNull);
      expect(motion.generation, 0);
    });

    test('a list left as it was moves nothing and keeps its generation', () {
      final motion = ListMotion(extentOf: (_) => 10)
        ..update({
          'a': ['x', 'y'],
        })
        ..update({
          'a': ['x', 'y'],
        });
      expect(motion.of('a', 'y'), isNull);
      expect(motion.generation, 0);
    });

    test('swapped items each start from the other one’s place, a row of 10 away', () {
      final motion = ListMotion(extentOf: (_) => 10)
        ..update({
          'a': ['x', 'y', 'z'],
        })
        ..update({
          'a': ['y', 'x', 'z'],
        });
      expect(motion.of('a', 'y')!.dy, 10);
      expect(motion.of('a', 'x')!.dy, -10);
      expect(motion.of('a', 'z'), isNull);
      expect(motion.generation, 1);
    });

    test('items below a removed one slide up by its height', () {
      final motion = ListMotion(extentOf: (id) => id == 'x' ? 40 : 10)
        ..update({
          'a': ['x', 'y', 'z'],
        })
        ..update({
          'a': ['y', 'z'],
        });
      expect(motion.of('a', 'y')!.dy, 40);
      expect(motion.of('a', 'z')!.dy, 40);
    });

    test('an item new to a list is fresh, in the list it joined only', () {
      final motion = ListMotion(extentOf: (_) => 10)
        ..update({
          'a': ['x'],
          'b': <String>[],
        })
        ..update({
          'a': <String>[],
          'b': ['x'],
        });
      expect(motion.of('b', 'x')!.fresh, isTrue);
      expect(motion.of('a', 'x'), isNull);
    });

    test('measured heights place the items, and an unmeasured one takes their average', () {
      final motion = ListMotion()
        ..measure('x', 30)
        ..measure('y', 50)
        ..update({
          'a': ['x', 'w'],
        })
        ..update({
          'a': ['w', 'x'],
        });
      // The average of 30 and 50 is 40; w was under x (30 down), x is now under w (40 down).
      expect(motion.of('a', 'w')!.dy, 30);
      expect(motion.of('a', 'x')!.dy, -40);
    });

    testWidgets('a change’s moves show while its frame builds, and are gone after', (tester) async {
      final motion = ListMotion(extentOf: (_) => 10);
      final order = ValueNotifier(['x', 'y']);
      ItemMove? built;
      await tester.pumpWidget(
        ValueListenableBuilder<List<String>>(
          valueListenable: order,
          builder: (context, ids, _) {
            motion.update({'a': ids});
            built = motion.of('a', 'y');
            return const SizedBox();
          },
        ),
      );
      expect(built, isNull);

      order.value = ['y', 'x'];
      await tester.pump();
      expect(built!.dy, 10);
      expect(motion.of('a', 'y'), isNull);
    });
  });
}
