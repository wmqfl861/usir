// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/error.dart';
import '../generated/api/task.dart';
import '../generated/api/updates.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of updates that [MockUpdatesApi] throws besides those of every
/// module ([MockErrors]).
abstract final class MockUpdateErrors {
  /// What the website has is not by the project.
  static const listRefused = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_UPDATE_LIST_REFUSED',
    message: 'not signed by the project (mock core)',
  );

  /// What came is not the package of the list.
  static const packageRefused = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_UPDATE_PACKAGE_REFUSED',
    message: 'not the package of the list (mock core)',
  );
}

/// The mock of [UpdatesApi], with a website in memory.
///
/// A test puts a version there ([published]), and ends each download itself
/// ([downloads]).
class MockUpdatesApi with MockOpaque implements UpdatesApi {
  /// The version on the website, if it is newer than the app. The app knows
  /// of it once it has looked.
  AppUpdate? published;

  /// What [look] and [lookIfDue] fail with, if they do.
  UsirError? problem;

  /// Whether it is time for the app to look by itself.
  bool isDue = true;

  /// How often the app has asked the website.
  int looks = 0;

  /// What [newer] streams.
  final MockValue<AppUpdate?> known = MockValue(null);

  /// What [download] has started, the last one at the end.
  final List<MockTaskHandle> downloads = [];

  /// Whether the package is there, which it is once a download has ended well.
  bool hasPackage = false;

  @override
  Stream<AppUpdate?> newer() => known.stream();

  @override
  Future<AppUpdate?> look() async {
    looks++;
    final problem = this.problem;
    if (problem != null) throw problem;
    isDue = false;
    if (known.value != published) known.value = published;
    return published;
  }

  @override
  Future<void> lookIfDue() async {
    if (isDue) await look();
  }

  @override
  Future<TaskHandle> download() async {
    final task = MockTaskHandle();
    downloads.add(task);
    final update = known.value;
    if (update == null || update.needsSdk != null) {
      task.finish(MockErrors.notFound);
    } else if (hasPackage) {
      task.finish();
    } else {
      task.wait().then((_) => hasPackage = true).ignore();
    }
    return task;
  }

  @override
  Future<String> package() async {
    if (!hasPackage) throw MockErrors.notFound;
    return '/cache/updates/usir.apk';
  }
}
