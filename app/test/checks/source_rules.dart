// SPDX-License-Identifier: AGPL-3.0-only

// Rules for the source code of the app that the compiler does not know:
// every text comes from the ARB files, and only the core library uses the
// network. source_rules_test.dart applies them to lib/.

import 'package:analyzer/dart/analysis/utilities.dart';
import 'package:analyzer/dart/ast/ast.dart';
import 'package:analyzer/dart/ast/syntactic_entity.dart';
import 'package:analyzer/dart/ast/token.dart';
import 'package:analyzer/dart/ast/visitor.dart';

/// The violations in one file, each with its line: `path:12: ...`.
typedef Rule = List<String> Function(String path, String source);

/// Finds texts for the user that are written into the code instead of the
/// ARB files of the feature (`l10n/`):
///
/// - Chinese in any string;
/// - letters in a string that is handed to something that shows it: to
///   [_showing], or as one of the arguments [_shown] of any call.
///
/// Names in the texts, such as "Google", belong into the ARB files too: a
/// text is there as a whole. Comments, keys and codes are not texts.
List<String> hardCodedTexts(String path, String source) {
  final found = <String>[];
  _parse(path, source, (unit, lineOf) {
    unit.accept(
      _Strings((node, text) {
        if (_chinese.hasMatch(text)) {
          found.add('$path:${lineOf(node)}: Chinese in the code: "$text"');
        } else if (_letter.hasMatch(text) && _isShown(node)) {
          found.add('$path:${lineOf(node)}: a text in the code: "$text"');
        }
      }),
    );
  });
  return found;
}

/// Finds uses of the network. Only the core library talks to servers; it
/// has the certificates, the proxies and the rules about what may go where.
/// Pictures come from it as files or bytes.
List<String> networkUses(String path, String source) {
  final found = <String>[];
  _parse(path, source, (unit, lineOf) {
    for (Token? at = unit.beginToken; at != null && !at.isEof; at = at.next) {
      final name = at.lexeme;
      final loads =
          _network.contains(name) ||
          _loaders.contains(name) && at.next?.lexeme == '(' ||
          _loaders.contains(name) &&
              at.previous?.lexeme == '.' &&
              _loadable.contains(at.previous?.previous?.lexeme);
      if (loads) found.add('$path:${lineOf(at)}: $name uses the network');
    }
    for (final directive in unit.directives.whereType<ImportDirective>()) {
      final uri = directive.uri.stringValue ?? '';
      if (_networkLibraries.any(uri.startsWith)) {
        found.add('$path:${lineOf(directive)}: $uri uses the network');
      }
    }
  });
  return found;
}

/// Finds fields that can lose their name:
///
/// - One with `labelText` cuts it off when the text is large. A
///   `LabeledField` writes it above the field then.
/// - One with nothing but a hint has none for screen readers as soon as the
///   user has typed something. A `HintedField` keeps it.
List<String> namelessFields(String path, String source) {
  final found = <String>[];
  _parse(path, source, (unit, lineOf) {
    unit.accept(
      _NamedArguments((node) {
        switch (node.name.lexeme) {
          case 'labelText':
            found.add('$path:${lineOf(node)}: a label that can be cut off');
          case 'hintText'
              when !_isWithin('LabeledField', node) &&
                  !_isWithin('HintedField', node):
            found.add('$path:${lineOf(node)}: a field with nothing but a hint');
        }
      }),
    );
  });
  return found;
}

/// Finds functions that close or replace the page on top after they have
/// waited for something ([_forThePageOnTop]). By then another page may be
/// there: the user has followed a notification or a link meanwhile, and would
/// lose what they look at. The page that waited says which one is meant.
///
/// Left alone is a page that stays until the user closes it, the last word
/// about what is over, and what comes after `backToPage`, which has closed
/// everything on top.
List<String> pagesOnTopAfterWaiting(String path, String source) {
  final found = <String>[];
  _parse(path, source, (unit, lineOf) {
    unit.accept(
      _Calls((node) {
        final name = node.methodName.name;
        final instead = _forThePageOnTop[name];
        if (instead == null || node.target != null) return;
        final stays = node.argumentList.arguments.any(
          (argument) => argument.toSource() == 'stays: true',
        );
        if (stays || !_hasWaited(node)) return;
        found.add('$path:${lineOf(node)}: $name after a wait, not $instead');
      }),
    );
  });
  return found;
}

/// Finds imports of [path] that start with one of [forbidden], both given
/// relative to `lib/`.
List<String> importsOf(
  String path,
  String source, {
  required List<String> forbidden,
}) {
  final found = <String>[];
  _parse(path, source, (unit, lineOf) {
    for (final directive in unit.directives.whereType<ImportDirective>()) {
      final uri = directive.uri.stringValue ?? '';
      final target = uri.startsWith('package:usir_app/')
          ? uri.substring('package:usir_app/'.length)
          : uri.contains(':')
          ? null
          : Uri.parse(path).resolve(uri).path;
      if (target != null && forbidden.any(target.startsWith)) {
        found.add('$path:${lineOf(directive)}: imports $target');
      }
    }
  });
  return found;
}

final _chinese = RegExp(r'\p{Script=Han}', unicode: true);
final _letter = RegExp(r'\p{L}', unicode: true);

/// Calls whose texts all go to the screen, or to a screen reader.
const _showing = {
  'Text',
  'SelectableText',
  'TextSpan',
  'Tooltip',
  'SectionRow',
  'CopyRow',
  'NoticeCard',
  'StatusBanner',
  'toast',
  'tell',
  'confirm',
};

/// Arguments that take a text to show, whatever they are given to.
const _shown = {
  'cancelLabel',
  'confirmLabel',
  'counterText',
  'detail',
  'errorText',
  'footer',
  'heading',
  'helper',
  'helperText',
  'hint',
  'hintText',
  'intro',
  'label',
  'labelText',
  'okLabel',
  'prefixText',
  'semanticLabel',
  'semanticsLabel',
  'subtitle',
  'suffixText',
  'text',
  'title',
  'tooltip',
};

/// The classes of `dart:io` and the widgets of Flutter that load something
/// from the network.
const _network = {
  'HttpClient',
  'HttpServer',
  'InternetAddress',
  'NetworkAssetBundle',
  'NetworkImage',
  'NetworkInterface',
  'RawDatagramSocket',
  'RawSecureServerSocket',
  'RawSecureSocket',
  'RawServerSocket',
  'RawSocket',
  'RawSynchronousSocket',
  'SecureServerSocket',
  'SecureSocket',
  'ServerSocket',
  'Socket',
  'WebSocket',
  'WebSocketTransformer',
};

/// Constructors of [_loadable] that load a picture from the network. The
/// first is a common word, so it counts only where it is called, or stands
/// behind one of those classes.
const _loaders = {'network', 'assetNetwork', 'memoryNetwork'};
const _loadable = {'FadeInImage', 'Image'};

const _networkLibraries = [
  'dart:html',
  'dart:js_interop',
  'package:dio/',
  'package:grpc/',
  'package:http/',
  'package:web/',
  'package:web_socket',
];

/// What closes or replaces the page on top, and what does the same for the
/// page that calls it (`shell/navigation.dart`).
const _forThePageOnTop = {
  'closePage': 'closePageOf',
  'replacePage': 'replacePageOf',
  'openOverFirstPage': 'replacePageOf with overFirst',
  'backToTabs': 'backToTabsFrom',
};

void _parse(
  String path,
  String source,
  void Function(CompilationUnit unit, int Function(SyntacticEntity at) lineOf)
  use,
) {
  final result = parseString(content: source, path: path);
  use(result.unit, (at) => result.lineInfo.getLocation(at.offset).lineNumber);
}

/// Whether the string [node] goes to the screen: it is an argument of a
/// call in [_showing], or one named in [_shown], perhaps as one side of a
/// condition.
bool _isShown(AstNode node) {
  AstNode child = node;
  AstNode? parent = node.parent;
  while (parent is ConditionalExpression ||
      parent is ParenthesizedExpression ||
      parent is AdjacentStrings ||
      parent is SwitchExpressionCase ||
      parent is SwitchExpression ||
      (parent is BinaryExpression &&
          (parent.operator.lexeme == '??' || parent.operator.lexeme == '+'))) {
    // The condition itself is not shown.
    if (parent is ConditionalExpression && parent.condition == child) {
      return false;
    }
    child = parent!;
    parent = parent.parent;
  }
  if (parent is NamedArgument) {
    if (_shown.contains(parent.name.lexeme)) return true;
    parent = parent.parent;
  }
  return parent is ArgumentList && _showing.contains(_calledWith(parent));
}

/// What is called with [arguments]: a function, or a class to make.
String _calledWith(ArgumentList arguments) {
  final call = arguments.parent!.toSource();
  return call
      .substring(0, call.indexOf('('))
      .replaceFirst(RegExp(r'^(const|new) '), '')
      .replaceFirst(RegExp(r'<.*$'), '');
}

/// Whether [node] is somewhere in the arguments of [name].
bool _isWithin(String name, AstNode node) {
  for (var above = node.parent; above != null; above = above.parent) {
    if (above is ArgumentList && _calledWith(above) == name) return true;
  }
  return false;
}

/// Whether the function around [call] may have waited for something before it,
/// and has not closed what came on top meanwhile.
bool _hasWaited(MethodInvocation call) {
  final function = call.thisOrAncestorOfType<FunctionBody>();
  if (function == null || !function.isAsynchronous) return false;
  final steps = _Steps(before: call);
  function.visitChildren(steps);
  return steps.hasWaited;
}

/// Goes through a function up to the call [before], but not into the functions
/// inside it.
class _Steps extends RecursiveAstVisitor<void> {
  _Steps({required this.before});

  final MethodInvocation before;

  /// Whether it has waited since it has last closed what is on top.
  bool hasWaited = false;

  @override
  void visitFunctionExpression(FunctionExpression node) {}

  @override
  void visitAwaitExpression(AwaitExpression node) {
    super.visitAwaitExpression(node);
    final isAround = node.offset <= before.offset && before.end <= node.end;
    if (!isAround && node.offset < before.end) hasWaited = true;
  }

  @override
  void visitMethodInvocation(MethodInvocation node) {
    super.visitMethodInvocation(node);
    final closesOthers =
        node.methodName.name == 'backToPage' && node.end <= before.offset;
    if (closesOthers) hasWaited = false;
  }
}

/// Visits every call.
class _Calls extends RecursiveAstVisitor<void> {
  _Calls(this.found);

  final void Function(MethodInvocation node) found;

  @override
  void visitMethodInvocation(MethodInvocation node) {
    found(node);
    super.visitMethodInvocation(node);
  }
}

/// Visits every argument with a name.
class _NamedArguments extends RecursiveAstVisitor<void> {
  _NamedArguments(this.found);

  final void Function(NamedArgument node) found;

  @override
  void visitNamedArgument(NamedArgument node) {
    found(node);
    super.visitNamedArgument(node);
  }
}

/// Visits every string, a string in several pieces once per piece, without
/// the values that go into it.
class _Strings extends RecursiveAstVisitor<void> {
  _Strings(this.found);

  final void Function(AstNode node, String text) found;

  @override
  void visitSimpleStringLiteral(SimpleStringLiteral node) {
    if (node.parent is Directive) return;
    found(node, node.value);
  }

  @override
  void visitStringInterpolation(StringInterpolation node) {
    found(
      node,
      node.elements.whereType<InterpolationString>().map((e) => e.value).join(),
    );
    super.visitStringInterpolation(node);
  }
}
