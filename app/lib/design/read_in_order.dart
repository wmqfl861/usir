// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// Has screen readers read the parts of [child] one by one, in the order on
/// the screen.
///
/// Without it all the texts in [child] become one, which comes before the
/// rows and buttons between them: what stands below a row and explains it
/// would be read first.
class ReadInOrder extends StatelessWidget {
  const ReadInOrder({super.key, required this.child});

  /// The parts.
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Semantics(explicitChildNodes: true, child: child);
}
