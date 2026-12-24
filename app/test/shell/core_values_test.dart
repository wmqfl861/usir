// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/shell/core_scope.dart';
import 'package:usir_app/shell/core_values.dart';

/// A stream of the core library that counts who listens.
class _Source<T> {
  _Source(T value) : _value = MockValue(value);

  final MockValue<T> _value;
  int opened = 0;
  int listening = 0;

  set value(T value) => _value.value = value;

  Stream<T> stream() {
    opened++;
    return Stream.multi((listener) {
      listening++;
      final changes = _value.stream().listen(listener.add);
      listener.onCancel = () {
        listening--;
        return changes.cancel();
      };
    });
  }
}

/// Lets a stream deliver, then draws what it changed.
Future<void> _pumpChange(WidgetTester tester) async {
  await tester.pump();
  await tester.pump();
}

void main() {
  setUpAll(installThrowingCore);

  Widget show(Widget child, {MockUsirApp? core}) => Directionality(
    textDirection: TextDirection.ltr,
    child: CoreScope(core: core ?? MockUsirApp(), child: child),
  );

  testWidgets('CoreValue follows a stream with one subscription', (
    tester,
  ) async {
    final source = _Source('one');
    final built = <String?>[];
    Widget page() => CoreValue<String>(
      stream: (core) => source.stream(),
      builder: (context, value) {
        built.add(value);
        return Text(value ?? '-');
      },
    );
    final core = MockUsirApp();

    await tester.pumpWidget(show(page(), core: core));
    expect(built, [null]);
    await tester.pump();
    expect(find.text('one'), findsOneWidget);

    // Building again does not subscribe again.
    await tester.pumpWidget(show(page(), core: core));
    source.value = 'two';
    await _pumpChange(tester);
    expect(find.text('two'), findsOneWidget);
    expect(source.opened, 1);

    // Another core library is another stream.
    await tester.pumpWidget(show(page()));
    await tester.pump();
    expect((source.opened, source.listening), (2, 1));

    await tester.pumpWidget(const SizedBox());
    expect(source.listening, 0);
  });

  testWidgets('CoreValue starts over when its arguments change', (
    tester,
  ) async {
    final sources = {'a': _Source('chat a'), 'b': _Source('chat b')};
    final core = MockUsirApp();
    Widget page(String chat) => show(
      core: core,
      CoreValue<String>(
        arguments: [chat],
        stream: (core) => sources[chat]!.stream(),
        builder: (context, value) => Text(value ?? 'waiting'),
      ),
    );

    await tester.pumpWidget(page('a'));
    await tester.pump();
    expect(find.text('chat a'), findsOneWidget);

    await tester.pumpWidget(page('b'));
    // Nothing of the other chat is left while the new one loads.
    expect(find.text('waiting'), findsOneWidget);
    await tester.pump();
    expect(find.text('chat b'), findsOneWidget);
    expect(sources['a']!.listening, 0);
  });

  testWidgets('CoreList applies the changes in order', (tester) async {
    final batches = StreamController<List<(String, int, String)>>();
    addTearDown(batches.close);
    await tester.pumpWidget(
      show(
        CoreList<String, (String, int, String)>(
          stream: (core) => batches.stream,
          apply: (items, change) => switch (change) {
            ('insert', final index, final item) => items.insert(index, item),
            (_, final index, _) => items.removeAt(index),
          },
          builder: (context, items) => Text(items?.join(' ') ?? 'waiting'),
        ),
      ),
    );
    expect(find.text('waiting'), findsOneWidget);
    batches.add([('insert', 0, 'a'), ('insert', 0, 'b')]);
    await _pumpChange(tester);
    expect(find.text('b a'), findsOneWidget);
    batches.add([('remove', 0, ''), ('insert', 1, 'c')]);
    await _pumpChange(tester);
    expect(find.text('a c'), findsOneWidget);
  });

  testWidgets('CoreList shows an empty list as one', (tester) async {
    await tester.pumpWidget(
      show(
        CoreList<String, String>(
          stream: (core) => Stream.value(const []),
          apply: (items, change) => items.add(change),
          builder: (context, items) => Text('${items?.length}'),
        ),
      ),
    );
    expect(find.text('null'), findsOneWidget);
    await _pumpChange(tester);
    expect(find.text('0'), findsOneWidget);
  });

  testWidgets('a suspended account can only be read, by a login that goes on', (
    tester,
  ) async {
    final phone = MockPhone.regular();
    final userId = phone.session.value.userId!;
    await tester.pumpWidget(
      show(
        ReadOnlyValue(
          builder: (context, readOnly) => LoggedInValue(
            builder: (context, loggedIn) => Text('$readOnly $loggedIn'),
          ),
        ),
        core: MockUsirApp(phone: phone),
      ),
    );
    // Before the first event everything is as it mostly is.
    expect(find.text('false true'), findsOneWidget);
    for (final (change, text) in [
      (() => phone.suspend(MockPhone.suspension()), 'true true'),
      (() => phone.suspend(null), 'false true'),
      (() => phone.endSession(SessionReason.loggedOut), 'true false'),
      (() => phone.signIn(userId), 'false true'),
    ]) {
      change();
      await _pumpChange(tester);
      expect(find.text(text), findsOneWidget);
    }
  });
}
