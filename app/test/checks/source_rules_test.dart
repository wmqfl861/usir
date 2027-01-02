// SPDX-License-Identifier: AGPL-3.0-only

// The rules of source_rules.dart, applied to the app, and the packages the
// app may be built from.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'source_rules.dart';

/// Where texts and network classes may stand: the bindings and constants
/// that tools generate, and the mock core with its invented people.
const _exempt = [
  'core_api/generated/',
  'core_api/mock/',
  'core_api/demo/',
  'generated/',
];

/// The packages the app itself uses, and why none of them reaches the
/// network from Dart. A new one goes in here with its reason.
const _direct = {
  'clock': 'the time, which tests can stop',
  'flutter': 'the framework; networkUses finds its few classes that load',
  'flutter_localizations': 'the texts of the framework',
  'flutter_rust_bridge': 'calls the core library in the same process',
  'freezed_annotation': 'annotations',
  'intl': 'formats dates and numbers',
  'material_ui': 'the widgets',
  'path_provider': 'asks the system for directories',
  'qr': 'works out the squares of a QR code',
  'usir_rust_builder': 'builds the core library into the app',
};

/// Packages that talk to servers, which must not come in through another
/// package either.
const _networkPackages = {
  'cached_network_image',
  'chopper',
  'cronet_http',
  'cupertino_http',
  'dio',
  'flutter_inappwebview',
  'grpc',
  'http',
  'http2',
  'mqtt_client',
  'socket_io_client',
  'web_socket',
  'web_socket_channel',
  'webview_flutter',
};

void main() {
  group('the app', () {
    test('has no texts in the code', () {
      expect(_apply(hardCodedTexts), isEmpty);
    });

    test('does not use the network', () {
      expect(_apply(networkUses), isEmpty);
    });

    test('has a name for every field at all times', () {
      expect(_apply(namelessFields), isEmpty);
    });

    test('leaves alone what the user opens while a page waits', () {
      // The app that measures has neither notifications nor links.
      bool isShipped(String found) => !found.startsWith('features/measure/');
      expect(_apply(pagesOnTopAfterWaiting).where(isShipped), isEmpty);
    });

    test('keeps the design free of features, texts and data', () {
      final found = _apply(
        (path, source) => path.startsWith('design/')
            ? importsOf(
                path,
                source,
                forbidden: ['core_api/', 'features/', 'generated/', 'shell/'],
              )
            : const [],
      );
      expect(found, isEmpty);
    });

    test('is built from packages that do not use the network', () {
      final graph = jsonDecode(
        File('.dart_tool/package_graph.json').readAsStringSync(),
      ) as Map<String, dynamic>;
      final dependencies = {
        for (final package in graph['packages'] as List<dynamic>)
          package['name'] as String: (package['dependencies'] as List<dynamic>)
              .cast<String>(),
      };
      expect(
        dependencies['usir_app'],
        unorderedEquals(_direct.keys),
        reason: 'say in _direct why a new package needs no network',
      );
      final all = <String>{};
      final open = [...dependencies['usir_app']!];
      while (open.isNotEmpty) {
        final package = open.removeLast();
        if (all.add(package)) open.addAll(dependencies[package]!);
      }
      expect(all.intersection(_networkPackages), isEmpty);
    });
  });

  group('hardCodedTexts', () {
    List<String> found(String expression) =>
        hardCodedTexts('a.dart', 'final x = $expression;');

    test('finds Chinese anywhere', () {
      expect(found("f('你好')"), hasLength(1));
      expect(found(r"'$name 你好'"), hasLength(1));
      expect(found("{'a': '好'}"), hasLength(1));
    });

    test('finds letters where they are shown', () {
      for (final expression in [
        "Text('Hello')",
        "const Text('Hello')",
        r"Text('$count unread')",
        "Text(empty ? 'Nothing' : name)",
        "Text(name ?? 'Nobody')",
        "Text(switch (n) { 0 => 'Nothing', _ => name })",
        "Text.rich(TextSpan(text: 'Hello'))",
        "InputDecoration(labelText: 'Name')",
        "UsirButton(label: 'Go', onPressed: null)",
        "SectionRow(title: name, value: 'On')",
        "toast(context, 'Done')",
      ]) {
        expect(found(expression), hasLength(1), reason: expression);
      }
    });

    test('leaves out what nobody reads', () {
      for (final expression in [
        "Key('me.session')",
        "Text(texts.hello)",
        r"Text('$done / $total')",
        "Text('·')",
        "Text(kind == 'a' ? one : other)",
        "Text(names['first'])",
        "error('no core library')",
        "MyWidget(id: 'abc')",
      ]) {
        expect(found(expression), isEmpty, reason: expression);
      }
      expect(hardCodedTexts('a.dart', '// 注释\nfinal x = 1;'), isEmpty);
    });

    test('names the line', () {
      expect(hardCodedTexts('a.dart', "\n\nfinal x = Text('Hello');"), [
        'a.dart:3: a text in the code: "Hello"',
      ]);
    });
  });

  group('networkUses', () {
    test('finds the classes that load something', () {
      for (final code in [
        'final c = HttpClient();',
        'final s = Socket.connect(host, 443);',
        'final s = WebSocket.connect(url);',
        'final i = Image.network(url);',
        'const i = NetworkImage(url);',
        'final i = FadeInImage.assetNetwork(placeholder: a, image: b);',
        'final Image i = .network(url);',
        'final load = Image.network;',
        'Future<RawSocket>? s;',
        "import 'package:http/http.dart';",
      ]) {
        expect(networkUses('a.dart', code), isNotEmpty, reason: code);
      }
    });

    test('leaves the rest alone', () {
      for (final code in [
        "import 'dart:io';\nfinal f = File(path);",
        'final i = Image.file(file);',
        "const s = 'HttpClient';",
        'const kind = NetworkKind.wifi;',
        'const kind = UsirErrorKind.network;',
        '// HttpClient\nfinal x = 1;',
      ]) {
        expect(networkUses('a.dart', code), isEmpty, reason: code);
      }
    });
  });

  group('namelessFields', () {
    test('finds the names of fields that do not last', () {
      for (final (decoration, problem) in [
        ('hintText: name', 'a field with nothing but a hint'),
        ('labelText: name', 'a label that can be cut off'),
      ]) {
        final code =
            'final f = TextField(\n'
            '  decoration: const InputDecoration($decoration),\n'
            ');';
        expect(namelessFields('a.dart', code), ['a.dart:2: $problem']);
      }
    });

    test('leaves the fields alone that keep theirs', () {
      for (final code in [
        'final f = LabeledField(label: name, field: (label) => TextField('
            'decoration: InputDecoration(label: label, hintText: example)));',
        'final f = HintedField(hint: name, controller: typed, '
            'field: (hint) => TextField('
            'decoration: InputDecoration(hintText: hint)));',
      ]) {
        expect(namelessFields('a.dart', code), isEmpty, reason: code);
      }
    });
  });

  group('pagesOnTopAfterWaiting', () {
    List<String> found(String body) => pagesOnTopAfterWaiting(
      'a.dart',
      'Future<void> go(BuildContext context) async {\n'
          '$body\n'
          '}',
    );

    test('finds what closes or replaces the one on top', () {
      for (final (body, name, instead) in [
        ('await save(); closePage(context);', 'closePage', 'closePageOf'),
        (
          'if (await save() && mounted) closePage<bool>(context, true);',
          'closePage',
          'closePageOf',
        ),
        ('closePage(context, await name());', 'closePage', 'closePageOf'),
        (
          'await save(); replacePage<void>(context, page);',
          'replacePage',
          'replacePageOf',
        ),
        (
          'await save(); await openOverFirstPage<void>(context, page);',
          'openOverFirstPage',
          'replacePageOf with overFirst',
        ),
        (
          'await logOut(); if (!mounted) return; backToTabs(context);',
          'backToTabs',
          'backToTabsFrom',
        ),
        (
          'backToPage(context); await save(); closePage(context);',
          'closePage',
          'closePageOf',
        ),
      ]) {
        expect(found(body), [
          'a.dart:2: $name after a wait, not $instead',
        ], reason: body);
      }
    });

    test('leaves the others alone', () {
      for (final body in [
        // Nobody has waited.
        'closePage(context); await save();',
        'await openOverFirstPage<void>(context, page);',
        'await show(onDone: () => closePage(context));',
        // The page that waited.
        'await save(); closePageOf(context);',
        'await save(); replacePageOf(context, page, overFirst: true);',
        // The last word about what is over.
        'await delete(); await openOverFirstPage(context, page, stays: true);',
        // Nothing is on top.
        'await save(); backToPage(context); replacePage<void>(context, page);',
        // Of something else.
        'await save(); file.closePage(context);',
      ]) {
        expect(found(body), isEmpty, reason: body);
      }
    });
  });

  test('importsOf follows relative and package imports', () {
    List<String> found(String import) => importsOf(
      'design/page.dart',
      "import '$import';",
      forbidden: ['features/'],
    );
    expect(found('../features/me/me_page.dart'), hasLength(1));
    expect(found('package:usir_app/features/me/me_page.dart'), hasLength(1));
    expect(found('tokens.dart'), isEmpty);
    expect(found('package:material_ui/material_ui.dart'), isEmpty);
  });
}

/// What [rule] finds in the code of the app.
List<String> _apply(Rule rule) {
  final lib = Directory('lib');
  final files =
      lib
          .listSync(recursive: true)
          .whereType<File>()
          .where((file) => file.path.endsWith('.dart'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));
  expect(files, isNotEmpty);
  return [
    for (final file in files)
      if (file.path.substring('lib/'.length) case final path
          when !_exempt.any(path.startsWith) && !path.contains('/l10n/'))
        ...rule(path, file.readAsStringSync()),
  ];
}
