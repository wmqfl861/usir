// SPDX-License-Identifier: AGPL-3.0-only

// What the components of design/ and features/common/ look like. The
// pictures in goldens/ double as the catalogue: look there for what there
// is before making something new.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/page_goldens.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'rows',
    page: () => UsirPage(
      title: '行 Rows',
      children: [
        Section(
          title: 'SectionRow',
          footer: '下面的说明，可以有好几句话。 An explanation of the rows above it.',
          children: [
            SectionRow(
              leading: const Avatar(id: '@lin:usir.test', name: '林小满'),
              title: '林小满',
              subtitle: '@lin:usir.test',
              onTap: () {},
            ),
            SectionRow(
              leading: const Icon(Icons.language),
              title: '语言',
              value: 'English',
              onTap: () {},
            ),
            SectionRow(
              title: 'Name',
              value: '一个长得放不下的值，换到下一行 A value too long for the line',
              onTap: () {},
            ),
            SectionRow(
              title: '通知 Notices',
              trailing: const CountBadge(count: 3),
              onTap: () {},
            ),
            const CopyRow(
              title: 'CopyRow',
              value: 'https://usir.example/u#lin',
            ),
          ],
        ),
        Section(
          title: 'SwitchRow, ChoiceRow',
          children: [
            SwitchRow(
              title: '开着 On',
              subtitle: '开关旁边的说明。 What the switch does.',
              value: true,
              onChanged: (_) {},
            ),
            SwitchRow(title: '关着 Off', value: false, onChanged: (_) {}),
            ChoiceRow(title: '选中 Selected', selected: true, onTap: () {}),
            ChoiceRow(title: '没有选 Not selected', selected: false, onTap: () {}),
          ],
        ),
        Section(
          children: [
            SectionRow(
              title: '注销账号 Delete account',
              danger: true,
              onTap: () {},
            ),
          ],
        ),
      ],
    ),
  );

  pageGolden(
    'buttons',
    page: () => UsirPage(
      title: 'UsirButton',
      children: [
        for (final danger in [false, true])
          Column(
            spacing: Gaps.s,
            children: [
              for (final rank in ButtonRank.values)
                UsirButton(
                  label: rank.name,
                  rank: rank,
                  danger: danger,
                  onPressed: () {},
                ),
            ],
          ),
        Column(
          spacing: Gaps.s,
          children: [
            for (final rank in ButtonRank.values)
              UsirButton(
                label: rank.name,
                rank: rank,
                busy: true,
                onPressed: () {},
              ),
          ],
        ),
        const UsirButton(label: '不能点 Off', onPressed: null),
        Wrap(
          spacing: Gaps.s,
          children: [
            UsirButton(
              label: '扫码 Scan',
              icon: Icons.qr_code_scanner,
              expand: false,
              onPressed: () {},
            ),
            UsirButton(
              label: '更多 More',
              rank: ButtonRank.secondary,
              expand: false,
              onPressed: () {},
            ),
          ],
        ),
      ],
    ),
  );

  pageGolden(
    'notices',
    page: () => UsirPage(
      title: '提示 Notices',
      banner: StatusBanner(text: 'StatusBanner：没有网络 No network', onTap: () {}),
      children: [
        for (final tone in Tone.values)
          NoticeCard(
            tone: tone,
            title: 'Tone.${tone.name}',
            text: '一段说明，可以有好几句话。 A text of one or more sentences.',
          ),
        NoticeCard(
          tone: Tone.warning,
          text: '带按钮的说明。 A text with something to do.',
          actions: [
            UsirButton(
              label: '去看看 Open',
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () {},
            ),
          ],
        ),
        const ErrorNotice(error: _offline),
      ],
    ),
  );

  pageGolden(
    'small_parts',
    page: () => UsirPage(
      title: '小件 Small parts',
      children: [
        Wrap(
          spacing: Gaps.s,
          runSpacing: Gaps.s,
          children: [
            for (final (index, name) in const [
              '林小满',
              'Ada',
              '周末爬山',
              'éloïse',
              '7',
              ' ',
            ].indexed)
              Avatar(
                id: '$index$name',
                name: name,
                kind: index.isEven ? AvatarKind.person : AvatarKind.community,
              ),
          ],
        ),
        const Row(
          spacing: Gaps.m,
          children: [
            CountBadge(count: 1),
            CountBadge(count: 28),
            CountBadge(count: 100),
            CountBadge(count: 5, quiet: true),
          ],
        ),
        Wrap(
          spacing: Gaps.s,
          runSpacing: Gaps.s,
          children: [
            const Tag(label: '直连 Direct', icon: Icons.bolt),
            for (final tone in Tone.values) Tag(label: tone.name, tone: tone),
          ],
        ),
        const ProgressLine(
          label: '正在导出 Exporting',
          value: 0.4,
          detail: '32 MB / 80 MB',
        ),
      ],
    ),
  );

  pageGolden(
    'fields',
    page: () => StepPage(
      step: (2, 4),
      heading: 'StepPage 一步一页',
      intro: '每一步的说明。 What this step is for.',
      actions: [
        UsirButton(label: '下一步 Next', onPressed: () {}),
        UsirButton(
          label: '以后再说 Later',
          rank: ButtonRank.plain,
          onPressed: () {},
        ),
      ],
      children: [
        const TextField(
          decoration: InputDecoration(
            labelText: 'TextField',
            hintText: 'name@example.com',
            helperText: '说明 Helper',
          ),
        ),
        SecretField(
          label: 'SecretField',
          controller: TextEditingController(text: 'secret'),
          error: '至少 12 个字符 At least 12 characters',
        ),
        CodeField(
          label: 'CodeField',
          controller: TextEditingController(text: '123456'),
        ),
      ],
    ),
  );

  pageGolden(
    'dialog',
    page: () => _Opener(
      open: (context) => confirm(
        context,
        title: '删除吗？ Delete it?',
        text: '删除以后找不回来。 There is no way to get it back.',
        confirmLabel: '删除 Delete',
        danger: true,
      ),
    ),
    act: (tester) => tester.tap(find.byKey(const Key('open'))),
  );

  pageGolden(
    'choices',
    page: () => _Opener(
      open: (context) => choose(
        context,
        title: '选一个 Pick one',
        choices: const [
          Choice(value: 1, label: '相册 Photos', icon: Icons.photo_outlined),
          Choice(
            value: 2,
            label: '文件 File',
            text: '最大 200 MB At most 200 MB',
            icon: Icons.insert_drive_file_outlined,
          ),
          Choice(
            value: 3,
            label: '删除 Delete',
            icon: Icons.delete_outline,
            danger: true,
          ),
        ],
      ),
    ),
    act: (tester) => tester.tap(find.byKey(const Key('open'))),
  );

  pageGolden(
    'empty',
    page: () => UsirPage.custom(
      title: 'PagePlaceholder',
      body: PagePlaceholder(
        icon: Icons.chat_bubble_outline,
        title: '还没有私聊 No chats yet',
        text: '下一步可以做什么。 What to do next.',
        action: UsirButton(label: '去做 Do it', expand: false, onPressed: () {}),
      ),
    ),
  );

  pageGolden(
    'failed',
    page: () => UsirPage.custom(
      title: 'PageError',
      body: PageError(error: _offline, onRetry: () {}),
    ),
  );

  pageGolden(
    'loading',
    page: () =>
        const UsirPage.custom(title: 'PageLoading', body: PageLoading()),
  );

  const lined = UsirPage(
    title: '标题 Title',
    subtitle: Text('一直要看到的一句话 What always shows'),
    actions: [
      IconButton(
        tooltip: 'More',
        onPressed: null,
        icon: Icon(Icons.more_horiz),
      ),
    ],
    children: [
      NoticeCard(text: 'subtitle 用在标题不够说清楚的页面上。 For what a title leaves open.'),
    ],
  );

  pageGolden('subtitle', page: () => lined);

  testWidgets('a line below the title is read after it, as one heading', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(UsirShell(core: MockUsirApp(), home: lined));
    await settle(tester);
    expect(
      tester.getSemantics(find.text('标题 Title')),
      isSemantics(
        label: '标题 Title\n一直要看到的一句话 What always shows',
        isHeader: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets('a line below the title shrinks and keeps its end', (
    tester,
  ) async {
    await tester.pumpWidget(
      UsirShell(
        core: MockUsirApp(),
        home: UsirPage(
          title: '标题 Title',
          subtitle: Text('一句很长的话。' * 20),
          children: const [],
        ),
      ),
    );
    await settle(tester);
    final line = tester.getRect(find.textContaining('一句很长的话'));
    expect(tester.getRect(find.byType(AppBar)).contains(line.topLeft), isTrue);
    expect(
      line.right,
      lessThanOrEqualTo(tester.getRect(find.byType(AppBar)).right),
    );
    expect(tester.takeException(), isNull);
  });
}

const _offline = UsirError(
  kind: ErrorKind.network,
  code: 'USIR_CLIENT_NETWORK',
  message: 'no network',
);

/// A page whose button opens a dialog or a sheet and tells when it closes.
class _Opener extends StatelessWidget {
  const _Opener({required this.open});

  final Future<Object?> Function(BuildContext context) open;

  @override
  Widget build(BuildContext context) => UsirPage(
    title: 'confirm, choose',
    children: [
      UsirButton(
        key: const Key('open'),
        label: '打开 Open',
        onPressed: () async {
          final result = await open(context);
          if (context.mounted) toast(context, '$result');
        },
      ),
    ],
  );
}
