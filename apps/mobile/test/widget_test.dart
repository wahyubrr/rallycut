import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rallycut/main.dart';

void expectExportVisible(WidgetTester tester) {
  final scroll = tester
      .widget<SingleChildScrollView>(find.byType(SingleChildScrollView).first)
      .controller!;
  expect(scroll.position.extentAfter, closeTo(0, 0.5));
  expect(find.text('Preview').hitTestable(), findsOneWidget);
  expect(find.text('Save to Photos').hitTestable(), findsOneWidget);
}

void main() {
  testWidgets('settings survive a restart without converting', (tester) async {
    Map? stored;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(bridge, (
      call,
    ) async {
      if (call.method == 'saveSettings') stored = call.arguments as Map;
      if (call.method == 'loadSettings') return stored;
      return null;
    });
    await tester.pumpWidget(const RallyCut());
    double x(String label) => tester.getCenter(find.text(label)).dx;
    expect(x('Highlight'), lessThan(x('Standard')));
    expect(x('Highlight'), lessThan(x('Fast')));
    expect(x('Separate clips'), lessThan(x('Combined')));
    for (final target in [
      find.byTooltip('More hits'),
      find.text('Combined'),
      find.text('Fast'),
    ]) {
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
    }
    expect(stored?['hits'], 4);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(const RallyCut());
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<SegmentedButton<Detection>>(
            find.byType(SegmentedButton<Detection>),
          )
          .selected,
      {Detection.fast},
    );
    expect(
      tester
          .widget<SegmentedButton<bool>>(find.byType(SegmentedButton<bool>))
          .selected,
      {false},
    );
  });

  testWidgets('pick a file, use Mac Highlight defaults and share', (
    tester,
  ) async {
    final calls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(bridge, (
      call,
    ) async {
      calls.add(call);
      if (call.method == 'files') return 'match.mov';
      if (call.method == 'preview') return {'index': 0, 'saved': []};
      if (call.method == 'convert') {
        return {
          'count': 3,
          'seconds': 67.0,
          'files': ['match_combined.mov'],
        };
      }
      return null;
    });
    await tester.pumpWidget(const RallyCut());
    await tester.tap(find.text('Files'));
    await tester.pumpAndSettle();
    expect(find.text('match.mov'), findsOneWidget);
    await tester.scrollUntilVisible(find.text('Combined'), 140);
    await tester.ensureVisible(find.text('Combined'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Combined'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Create highlights'), 140);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Create highlights'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create highlights'));
    await tester.pumpAndSettle();
    expect(calls.last.arguments, {
      'mode': 2,
      'hits': 3,
      'gap': 4.0,
      'before': 2.5,
      'after': 2.5,
      'bridge': true,
      'motion': true,
      'strokes': true,
      'threshold': 9.0,
      'precise': false,
      'split': false,
    });
    expect(find.text('Export complete'), findsOneWidget);
    expect(find.textContaining('1 MOV'), findsWidgets);
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 30));
    expect(find.text('Export complete'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.text('Export complete'), findsNothing);
    expectExportVisible(tester);
    await tester.tap(find.text('Preview'));
    await tester.pumpAndSettle();
    expect(calls.last.method, 'preview');
    expect(calls.last.arguments, {'index': 0, 'saved': []});
    await tester.scrollUntilVisible(find.text('Share'), 140);
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    expect(calls.last.method, 'share');
    await tester.scrollUntilVisible(find.text('Save to Photos'), 140);
    await tester.tap(find.text('Save to Photos'));
    await tester.pumpAndSettle();
    expect(calls.last.method, 'save');
    expect(find.text('Saved to Photos'), findsOneWidget);
  });
  testWidgets('customize Highlight and quality before conversion', (
    tester,
  ) async {
    final calls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(bridge, (
      call,
    ) async {
      calls.add(call);
      if (call.method == 'files') return 'match.mov';
      return null;
    });
    await tester.pumpWidget(const RallyCut());
    Future<void> tap(String title) async {
      final target = find.text(title);
      await tester.scrollUntilVisible(
        target,
        110,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
    }

    await tap('Files');
    await tap('Highlight');
    await tester.tap(find.byTooltip('More hits'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('After last hit'), 100);
    final sliders = tester.widgetList<Slider>(find.byType(Slider)).toList();
    sliders[0].onChanged!(3.5);
    sliders[1].onChanged!(1.0);
    sliders[2].onChanged!(2.0);
    await tester.pumpAndSettle();
    await tap('Allow missed hits');
    await tap('Verify player movement');
    expect(find.text('Require two stroke-like movements'), findsNothing);
    await tap('Verify player movement');
    await tap('Require two stroke-like movements');
    await tap('Detection and quality');
    await tester.scrollUntilVisible(
      find.text('Detection threshold'),
      100,
      scrollable: find.byType(Scrollable).first,
    );
    tester.widget<Slider>(find.byType(Slider).last).onChanged!(12);
    await tester.enterText(find.byType(TextFormField), '90,0,50,100');
    await tester.pumpAndSettle();
    expect(find.text('Check the court area'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField), '10, 50, 80, 50');
    await tester.pumpAndSettle();
    await tap('Precise cuts');
    await tap('Create highlights');
    expect(calls.last.arguments, {
      'mode': 2,
      'hits': 4,
      'gap': 3.5,
      'before': 1.0,
      'after': 2.0,
      'bridge': false,
      'motion': true,
      'strokes': false,
      'threshold': 12.0,
      'precise': true,
      'split': true,
      'left': 10.0,
      'top': 50.0,
      'width': 80.0,
      'height': 50.0,
    });
  });
  testWidgets('audio-only Highlight skips video settings', (tester) async {
    Map? arguments;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(bridge, (
      call,
    ) async {
      if (call.method == 'files') return 'match.mov';
      if (call.method == 'convert') arguments = call.arguments as Map;
      return null;
    });
    await tester.pumpWidget(const RallyCut());
    for (final name in [
      'Files',
      'Highlight',
      'Verify player movement',
      'Detection and quality',
      'Create highlights',
    ]) {
      final target = find.text(name);
      await tester.scrollUntilVisible(target, 100);
      await tester.pumpAndSettle();
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
    }
    expect(find.byType(TextFormField), findsNothing);
    expect(arguments?['mode'], 2);
    expect(arguments?['motion'], false);
    expect(arguments?['strokes'], false);
    expect(arguments?.containsKey('left'), false);
  });
  testWidgets(
    'split export previews and saves selected clips without duplicates',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(375, 667));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final calls = <MethodCall>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(bridge, (
        call,
      ) async {
        calls.add(call);
        if (call.method == 'files') return 'match.mov';
        // Simulate swiping back to the first clip and saving it in Preview.
        if (call.method == 'preview') {
          if (call.arguments['saved'].length == 2) {
            return {
              'index': 0,
              'saved': [1],
              'count': 2,
              'seconds': 15.0,
            };
          }
          return {
            'index': 0,
            'saved': [0],
          };
        }
        if (call.method == 'convert') {
          return {
            'count': 2,
            'seconds': 12.0,
            'files': ['match_001.mov', 'match_002.mov'],
          };
        }
        return null;
      });
      await tester.pumpWidget(const RallyCut());
      Future<void> tap(Finder target) async {
        await tester.scrollUntilVisible(target, 100);
        await tester.pumpAndSettle();
        await tester.ensureVisible(target);
        await tester.pumpAndSettle();
        await tester.tap(target);
        await tester.pumpAndSettle();
      }

      await tap(find.text('Files'));

      await tap(find.text('Create highlights'));
      expect(calls.last.arguments['split'], true);
      expect(calls.last.arguments['mode'], 2);
      expect(find.text('Export complete'), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.textContaining('2 MOVs'),
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expectExportVisible(tester);
      await tap(find.text('Share all'));
      expect(calls.last.method, 'share');
      expect(calls.last.arguments, [0, 1]);
      await tap(find.byTooltip('Next clip'));
      expect(find.text('match_002.mov'), findsOneWidget);
      await tap(find.text('Preview'));
      expect(calls.last.method, 'preview');
      expect(calls.last.arguments, {'index': 1, 'saved': []});
      expect(find.text('match_001.mov'), findsOneWidget);
      await tap(find.text('Share'));
      expect(calls.last.arguments, [0]);
      expect(find.text('Saved to Photos'), findsOneWidget);
      await tap(find.text('Save remaining to Photos'));
      expect(calls.last.method, 'save');
      expect(calls.last.arguments, [1]);
      expect(find.text('All saved to Photos'), findsOneWidget);
      await tap(find.text('Preview'));
      expect(find.textContaining('0:15'), findsOneWidget);
      await tap(find.text('Save remaining to Photos'));
      expect(calls.last.arguments, [0]);
    },
  );
}
