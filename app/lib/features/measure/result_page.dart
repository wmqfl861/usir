// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/diagnostics.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_log.dart';
import 'step_rows.dart';

/// What one file with results says; the tester shares or deletes it here.
class ResultPage extends StatefulWidget {
  const ResultPage({super.key, required this.kit, required this.file});

  /// What the pages work with.
  final MeasureKit kit;

  /// The file.
  final ResultFile file;

  @override
  State<ResultPage> createState() => _ResultPageState();
}

class _ResultPageState extends State<ResultPage> {
  late final List<Measurement> _results = widget.kit.log.read(widget.file);

  Future<void> _delete() async {
    final texts = MeasureLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.measureDeleteAsk,
      text: texts.measureDeleteText,
      confirmLabel: texts.measureDelete,
      danger: true,
    );
    if (!sure) return;
    widget.kit.log.delete(widget.file);
    if (mounted) closePage<void>(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return UsirPage(
      title: widget.file.label,
      children: [
        StepRows(results: _results),
        UsirButton(
          key: const Key('measure.share'),
          icon: Icons.ios_share,
          label: texts.measureShare,
          onPressed: () => widget.kit.share(widget.file),
        ),
        UsirButton(
          key: const Key('measure.delete'),
          label: texts.measureDelete,
          rank: ButtonRank.plain,
          danger: true,
          onPressed: _delete,
        ),
      ],
    );
  }
}
