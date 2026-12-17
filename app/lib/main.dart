// SPDX-License-Identifier: AGPL-3.0-only

// The app's entry point. For now a placeholder screen: 0B adds the three
// tabs, the mock core and the start-up that opens the core library.

import 'package:material_ui/material_ui.dart';

void main() {
  runApp(const UsirApp());
}

/// The root widget.
class UsirApp extends StatelessWidget {
  const UsirApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(
      title: 'U社',
      home: Scaffold(body: Center(child: Text('U社'))),
    );
  }
}
