// SPDX-License-Identifier: AGPL-3.0-only

// What the mock interface objects share. Every mock implements the
// abstract class that the bindings generate for its Rust object, so a new
// Rust method fails to compile here until its mock exists too.

import 'dart:async';

import '../generated/api/error.dart';

/// The members of `RustOpaqueInterface`. The real objects free their Rust
/// side with them; a mock only remembers the call.
mixin MockOpaque {
  bool _disposed = false;

  /// Marks the object as disposed.
  void dispose() => _disposed = true;

  /// Whether [dispose] was called.
  bool get isDisposed => _disposed;
}

/// A value that the mock core streams the way the real one does: the
/// current value first, then every change.
class MockValue<T> {
  MockValue(this._value);

  T _value;
  final _changes = StreamController<T>.broadcast(sync: true);

  /// The current value.
  T get value => _value;

  /// Changes the value and tells every listener.
  set value(T value) {
    _value = value;
    _changes.add(value);
  }

  /// A new stream: the current value, then the changes.
  Stream<T> stream() => Stream<T>.multi((listener) {
    listener.add(_value);
    final changes = _changes.stream.listen(listener.add);
    listener.onCancel = changes.cancel;
  });
}

/// The errors the mocks throw, with the codes of the core library
/// (`usir_types::error::codes`).
abstract final class MockErrors {
  /// The request is invalid.
  static const invalidInput = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_CLIENT_INVALID_INPUT',
    message: 'invalid input (mock core)',
  );

  /// The operation was cancelled.
  static const cancelled = UsirError(
    kind: ErrorKind.cancelled,
    code: 'USIR_CLIENT_CANCELLED',
    message: 'cancelled by the app (mock core)',
  );

  /// The thing asked for does not exist.
  static const notFound = UsirError(
    kind: ErrorKind.notFound,
    code: 'USIR_CLIENT_NOT_FOUND',
    message: 'not found (mock core)',
  );

  /// No session, or one that can only read.
  static const noSession = UsirError(
    kind: ErrorKind.unauthorized,
    code: 'USIR_CLIENT_NO_SESSION',
    message: 'no session (mock core)',
  );

  /// The operator of the server has suspended the account, which this is
  /// one of the things for that it cannot do.
  static const suspended = UsirError(
    kind: ErrorKind.forbidden,
    code: 'M_USER_SUSPENDED',
    message: 'the account is suspended (mock core)',
  );

  /// The function is not for this account, or not implemented.
  static const unsupported = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_CLIENT_UNSUPPORTED',
    message: 'not supported (mock core)',
  );

  /// The network or the server cannot be reached.
  static const offline = UsirError(
    kind: ErrorKind.network,
    code: 'USIR_CLIENT_NETWORK',
    message: 'the server cannot be reached (mock core)',
  );

  /// Another process holds the archive. `UsirApp.open` can fail with it.
  static const archiveBusy = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_ARCHIVE_BUSY',
    message: 'the archive is locked (mock core)',
  );

  /// The phone has no space left. `UsirApp.open` can fail with it.
  static const storageFull = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_ARCHIVE_STORAGE_FULL',
    message: 'no space left on this phone (mock core)',
  );
}
