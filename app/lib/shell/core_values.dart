// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/session.dart';
import 'core_scope.dart';

/// Builds on the latest value of a stream of the core library.
///
/// The streams of the core library give the current value first and then
/// every change, so [builder] gets null only until the first one arrives,
/// usually within a frame. The widget subscribes once and stays subscribed
/// as long as it is there; it subscribes anew when the core library or
/// [arguments] change, so name in [arguments] whatever [stream] uses from
/// the widget around it:
///
/// ```dart
/// CoreValue(
///   arguments: [chatId],
///   stream: (core) => core.chats().chatSettings(chatId: chatId),
///   builder: (context, settings) => ...,
/// )
/// ```
class CoreValue<T> extends StatefulWidget {
  const CoreValue({
    super.key,
    required this.stream,
    this.arguments = const [],
    required this.builder,
  });

  /// Asks the core library for the stream.
  final Stream<T> Function(UsirApp core) stream;

  /// What [stream] depends on besides the core library.
  final List<Object?> arguments;

  /// Builds on the latest value, or on null before the first one.
  final Widget Function(BuildContext context, T? value) builder;

  @override
  State<CoreValue<T>> createState() => _CoreValueState<T>();
}

class _CoreValueState<T> extends _CoreSubscription<CoreValue<T>, T> {
  T? _value;

  @override
  Stream<T> open(UsirApp core) => widget.stream(core);

  @override
  List<Object?> argumentsOf(CoreValue<T> widget) => widget.arguments;

  @override
  void reset() => _value = null;

  @override
  void take(T value) => _value = value;

  @override
  Widget build(BuildContext context) => widget.builder(context, _value);
}

/// Builds on a list that the core library streams as batches of changes
/// (`core/usir-ffi/src/api/mod.rs`, "Streams").
///
/// [apply] makes one change to the list; the ones for the lists of C1 are in
/// `core_api/list_changes.dart`. [builder] gets null until the first batch
/// arrives. The list it gets is the same object every time and changes with
/// the next batch: do not keep it, and do not compare it with the last one.
///
/// ```dart
/// CoreList(
///   stream: (core) => core.chats().chatList(),
///   apply: applyChatChange,
///   builder: (context, chats) => ...,
/// )
/// ```
class CoreList<T, D> extends StatefulWidget {
  const CoreList({
    super.key,
    required this.stream,
    this.arguments = const [],
    required this.apply,
    required this.builder,
  });

  /// Asks the core library for the stream.
  final Stream<List<D>> Function(UsirApp core) stream;

  /// What [stream] depends on besides the core library.
  final List<Object?> arguments;

  /// Makes one change to the list.
  final void Function(List<T> items, D change) apply;

  /// Builds on the list, or on null before the first batch.
  final Widget Function(BuildContext context, List<T>? items) builder;

  @override
  State<CoreList<T, D>> createState() => _CoreListState<T, D>();
}

class _CoreListState<T, D> extends _CoreSubscription<CoreList<T, D>, List<D>> {
  List<T>? _items;

  @override
  Stream<List<D>> open(UsirApp core) => widget.stream(core);

  @override
  List<Object?> argumentsOf(CoreList<T, D> widget) => widget.arguments;

  @override
  void reset() => _items = null;

  @override
  void take(List<D> batch) {
    final items = _items ??= [];
    for (final change in batch) {
      widget.apply(items, change);
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _items);
}

/// Builds on whether the account can only be read now, for example because
/// it moved on to another phone, or its server has suspended it: then the
/// user can say nothing and change nothing there. For what takes no more than
/// a login see [LoggedInValue].
class ReadOnlyValue extends StatelessWidget {
  const ReadOnlyValue({super.key, required this.builder});

  /// Builds on whether it is so.
  final Widget Function(BuildContext context, bool readOnly) builder;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) =>
        builder(context, session?.phase == SessionPhase.readOnly),
  );
}

/// Builds on whether this phone is logged in to the account, as it is to a
/// suspended one, too ([SessionLogin.isLoggedIn]).
class LoggedInValue extends StatelessWidget {
  const LoggedInValue({super.key, required this.builder});

  /// Builds on whether it is so.
  final Widget Function(BuildContext context, bool loggedIn) builder;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) =>
        builder(context, session?.isLoggedIn ?? true),
  );
}

/// One subscription to a stream of the core library, kept for as long as
/// the core library and the arguments stay the same.
abstract class _CoreSubscription<W extends StatefulWidget, E> extends State<W> {
  UsirApp? _core;
  StreamSubscription<E>? _subscription;

  /// Asks the core library for the stream.
  Stream<E> open(UsirApp core);

  /// What the stream of [widget] depends on besides the core library.
  List<Object?> argumentsOf(W widget);

  /// Forgets what came from the last stream.
  void reset();

  /// Takes what the stream gives.
  void take(E event);

  void _subscribe() {
    _subscription?.cancel();
    reset();
    // The streams of C1 do not fail (#383); if one does, that is a bug, and
    // it goes where the other uncaught errors go.
    _subscription = open(_core!).listen((event) => setState(() => take(event)));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _subscribe();
  }

  @override
  void didUpdateWidget(W oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!listEquals(argumentsOf(oldWidget), argumentsOf(widget))) _subscribe();
  }

  @override
  void dispose() {
    _subscription?.cancel();
    super.dispose();
  }
}
