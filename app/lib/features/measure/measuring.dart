// SPDX-License-Identifier: AGPL-3.0-only

// What the pages that measure something have in common.

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'l10n/measure_localizations.dart';
import 'measurement_run.dart';

/// Asks before the user leaves [child] while something is measured there:
/// leaving stops it.
class LeavingStops extends StatelessWidget {
  const LeavingStops({
    super.key,
    required this.run,
    required this.means,
    required this.child,
  });

  /// The measurement of the page.
  final MeasurementRun run;

  /// What stopping it means for the results.
  final String means;

  /// The page.
  final Widget child;

  Future<void> _ask(BuildContext context) async {
    final texts = MeasureLocalizations.of(context);
    final leave = await confirm(
      context,
      title: texts.measureLeave,
      text: means,
      confirmLabel: texts.measureStop,
    );
    if (!leave) return;
    await run.stop();
    if (context.mounted) closePage<void>(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: run,
    builder: (context, child) => PopScope<Object?>(
      canPop: !run.running,
      onPopInvokedWithResult: (left, _) {
        if (!left) _ask(context);
      },
      child: child!,
    ),
    child: child,
  );
}

/// The end of a measurement: its results are there to be shared.
class SavedNotice extends StatelessWidget {
  const SavedNotice({super.key, required this.onShare});

  /// Shares them.
  final VoidCallback onShare;

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return NoticeCard(
      tone: Tone.success,
      text: texts.measureSaved,
      actions: [
        UsirButton(
          key: const Key('measure.share'),
          label: texts.measureShare,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: onShare,
        ),
      ],
    );
  }
}

/// The button that stops [run].
class StopButton extends StatelessWidget {
  const StopButton({super.key, required this.run});

  /// The measurement.
  final MeasurementRun run;

  @override
  Widget build(BuildContext context) => UsirButton(
    key: const Key('measure.stop'),
    label: MeasureLocalizations.of(context).measureStop,
    rank: ButtonRank.secondary,
    onPressed: run.stop,
  );
}

/// A field for a few words of the tester.
class MeasureField extends StatelessWidget {
  const MeasureField({
    super.key,
    required this.controller,
    required this.label,
    required this.helper,
    required this.enabled,
    this.keyboard,
    this.longest,
  });

  /// What is in it.
  final TextEditingController controller;

  /// What to type into it.
  final String label;

  /// An example, or where to find it.
  final String helper;

  /// Whether it can be changed now.
  final bool enabled;

  /// The keyboard for it.
  final TextInputType? keyboard;

  /// How many characters it takes.
  final int? longest;

  @override
  Widget build(BuildContext context) => LabeledField(
    label: label,
    field: (label) => TextField(
      controller: controller,
      enabled: enabled,
      autocorrect: false,
      keyboardType: keyboard,
      inputFormatters: [
        if (longest case final longest?)
          LengthLimitingTextInputFormatter(longest),
      ],
      decoration: InputDecoration(label: label, helperText: helper),
    ),
  );
}

/// What to tell a tester about [error].
String measureErrorText(BuildContext context, UsirError error) =>
    switch (error.code) {
      'USIR_DIAGNOSTICS_BUSY' => MeasureLocalizations.of(context).measureBusy,
      _ => errorText(context, error),
    };
