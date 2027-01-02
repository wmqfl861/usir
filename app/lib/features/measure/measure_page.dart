// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/demo/demo_core.dart';
import '../../design/design.dart';
import '../../platform/phone.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../conversation/scroll_test/scroll_test_page.dart';
import 'archive_page.dart';
import 'connection_page.dart';
import 'direct_page.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_log.dart';
import 'notices_page.dart';
import 'result_page.dart';

/// The first page of the measuring app: what a tester can measure, and what
/// they have measured.
class MeasurePage extends StatefulWidget {
  const MeasurePage({super.key, required this.kit});

  /// What the pages work with.
  final MeasureKit kit;

  @override
  State<MeasurePage> createState() => _MeasurePageState();
}

class _MeasurePageState extends State<MeasurePage> {
  late List<ResultFile> _files = widget.kit.log.files();
  late final Future<PhoneModel> _phone = widget.kit.phone.model();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _started());
  }

  /// The app has started: its first page is there.
  Future<void> _started() async {
    final kit = widget.kit;
    kit.startedIn ??= await kit.phone.sinceStart();
  }

  Future<void> _open(Widget page) async {
    await openPage<void>(context, page);
    if (mounted) setState(() => _files = widget.kit.log.files());
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    final kit = widget.kit;
    return UsirPage(
      title: texts.measureTitle,
      children: [
        NoticeCard(text: texts.measureAbout),
        Section(
          title: texts.measureTests,
          children: [
            SectionRow(
              key: const Key('measure.connection'),
              leading: const Icon(Icons.language),
              title: texts.measureConnection,
              subtitle: texts.measureConnectionAbout,
              onTap: () => _open(ConnectionPage(kit: kit)),
            ),
            SectionRow(
              key: const Key('measure.direct'),
              leading: const Icon(Icons.sync_alt),
              title: texts.measureDirect,
              subtitle: texts.measureDirectAbout,
              onTap: () => _open(DirectPage(kit: kit)),
            ),
            SectionRow(
              key: const Key('measure.archive'),
              leading: const Icon(Icons.inventory_2_outlined),
              title: texts.measureArchive,
              subtitle: texts.measureArchiveAbout,
              onTap: () => _open(ArchivePage(kit: kit)),
            ),
            if (kit.startPush != null)
              SectionRow(
                key: const Key('measure.notices'),
                leading: const Icon(Icons.notifications_outlined),
                title: texts.measureNotices,
                subtitle: texts.measureNoticesAbout,
                onTap: () => _open(NoticesPage(kit: kit, push: kit.push)),
              ),
            SectionRow(
              key: const Key('measure.scrolling'),
              leading: const Icon(Icons.swipe_vertical_outlined),
              title: texts.measureScrolling,
              subtitle: texts.measureScrollingAbout,
              // It keeps its result to itself, and its messages are made up:
              // the pictures in them come from the demo core.
              onTap: () => openPage<void>(
                context,
                CoreScope(core: demoCore(), child: const ScrollTestPage()),
              ),
            ),
          ],
        ),
        Section(
          title: texts.measureResults,
          children: [
            if (_files.isEmpty) SectionRow(title: texts.measureNoResults),
            for (final (index, file) in _files.indexed)
              SectionRow(
                key: Key('measure.result.$index'),
                title: file.label,
                subtitle: fullTime(context, file.changed),
                value: texts.measureResultCount(file.count),
                onTap: () => _open(ResultPage(kit: kit, file: file)),
              ),
          ],
        ),
        FutureBuilder(
          future: _phone,
          builder: (context, phone) => switch (phone.data) {
            null => const SizedBox.shrink(),
            final phone => Section(
              title: texts.measurePhone,
              children: [
                SectionRow(title: texts.measureModel, value: phone.model),
                SectionRow(title: texts.measureSystem, value: phone.system),
                SectionRow(title: texts.measureKernel, value: phone.kernel),
                if (phone.keyInHardware case final inHardware?)
                  SectionRow(
                    title: texts.measureKey,
                    value: inHardware
                        ? texts.measureKeyInHardware
                        : texts.measureKeyInSoftware,
                  ),
              ],
            ),
          },
        ),
      ],
    );
  }
}
