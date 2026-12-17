// SPDX-License-Identifier: AGPL-3.0-only

// A stand-in for the core library that fails every call, for tests that
// run against the mock core.

import '../generated/frb_generated.dart';

/// Installs [ThrowingRustLibApi] as the core library. Call it once per test
/// file, in `setUpAll`, before any test uses the mock core.
void installThrowingCore() => RustLib.initMock(api: ThrowingRustLibApi());

/// Fails every call into the core library. Only instance methods of the
/// interface objects can be mocked; a static method, a free function or a
/// method of a data type calls the core library directly. With this
/// installed, such a call fails the test with an error that names it,
/// instead of reaching for a library that is not there.
class ThrowingRustLibApi implements RustLibApi {
  @override
  dynamic noSuchMethod(Invocation invocation) => throw StateError(
    'The mock core cannot stand in for ${invocation.memberName}: only '
    'instance methods of interface objects can be mocked. See the rules in '
    'core/usir-ffi/src/api/mod.rs.',
  );
}
