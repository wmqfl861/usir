// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/directory.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/follow_link.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_page.dart';
import '../communities/community_value.dart';
import '../communities/preview_page.dart';
import 'card_row.dart';
import 'categories.dart';
import 'directory_search.dart';
import 'l10n/directory_localizations.dart';

/// Searches the public communities: by interest, by a tag and by keywords.
/// With nothing of that it shows all of them, the largest first.
///
/// The field takes links as well. What looks like one never goes to the
/// directory: the community or the person behind it may not be public.
class DirectorySearchPage extends StatefulWidget {
  const DirectorySearchPage({
    super.key,
    this.categories,
    this.category,
    this.tag,
    this.typing = false,
  });

  /// The interests, when the app has them already.
  final List<DirectoryCategory>? categories;

  /// The key of the interest to begin with.
  final String? category;

  /// The tag to begin with.
  final String? tag;

  /// Whether the user came to type.
  final bool typing;

  @override
  State<DirectorySearchPage> createState() => _DirectorySearchPageState();
}

class _DirectorySearchPageState extends State<DirectorySearchPage> {
  late final _search = DirectorySearch(
    (query) => CoreScope.of(context).directory().search(query: query),
  );
  final _field = TextEditingController();
  late String? _category = widget.category;
  late String? _tag = widget.tag;

  /// The keywords of the search on the page. What is in the field counts
  /// only once the user says so: half a word finds nothing.
  String _words = '';
  bool _started = false;

  /// As many as the directory takes.
  static const _maxLength = 100;

  static final _link = RegExp('://|^usir:|/[uc]#', caseSensitive: false);

  String get _typed => _field.text.trim();

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    _look();
  }

  @override
  void dispose() {
    _search.dispose();
    _field.dispose();
    super.dispose();
  }

  void _look() => _search.start(
    DirectoryQuery(
      text: _words.isEmpty ? null : _words,
      category: _category,
      tag: _tag,
    ),
  );

  void _onTyped() {
    // An empty field looks for nothing, without a word from the user.
    if (_typed.isEmpty && _words.isNotEmpty) {
      _words = '';
      _look();
    }
    setState(() {});
  }

  void _onSubmitted() {
    final typed = _typed;
    if (_link.hasMatch(typed)) {
      followLink(context, link: _field.text, entry: const LinkEntry.paste());
      return;
    }
    if (typed == _words || typed.runes.length > _maxLength) return;
    FocusScope.of(context).unfocus();
    setState(() => _words = typed);
    _look();
  }

  void _onClear() {
    _field.clear();
    _onTyped();
  }

  void _onCategory(String? category) {
    if (category == _category) return;
    setState(() => _category = category);
    _look();
  }

  void _onTagOff() {
    setState(() => _tag = null);
    _look();
  }

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: DirectoryLocalizations.of(context).directoryTitle,
    body: ContentWidth(
      child: CommunitiesValue(
        builder: (context, communities) => ListenableBuilder(
          listenable: _search,
          builder: (context, _) => CustomScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverToBoxAdapter(child: _searchField(context)),
              if (_typed != _words)
                SliverToBoxAdapter(child: _typedRow(context))
              else ...[
                SliverToBoxAdapter(child: _narrow(context)),
                ..._results(context, {
                  for (final community
                      in communities ?? const <CommunityView>[])
                    community.communityId: community,
                }),
              ],
            ],
          ),
        ),
      ),
    ),
  );

  Widget _searchField(BuildContext context) {
    final texts = DirectoryLocalizations.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, Gaps.s),
      child: HintedField(
        hint: texts.directoryField,
        controller: _field,
        hasIcon: true,
        field: (hint) => TextField(
          key: const Key('directory.field'),
          controller: _field,
          autofocus: widget.typing,
          textInputAction: TextInputAction.search,
          onChanged: (_) => _onTyped(),
          onSubmitted: (_) => _onSubmitted(),
          decoration: InputDecoration(
            hintText: hint,
            prefixIcon: const Icon(Icons.search),
            suffixIcon: _field.text.isEmpty
                ? null
                : IconButton(
                    key: const Key('directory.clear'),
                    tooltip: texts.directoryClear,
                    icon: const Icon(Icons.close),
                    onPressed: _onClear,
                  ),
          ),
        ),
      ),
    );
  }

  /// What to do with what is in the field.
  Widget _typedRow(BuildContext context) {
    final texts = DirectoryLocalizations.of(context);
    final typed = _typed;
    final row = _link.hasMatch(typed)
        ? SectionRow(
            key: const Key('directory.open'),
            leading: const Icon(Icons.link),
            title: texts.directoryOpenLink,
            subtitle: texts.directoryLinkStays,
            opens: true,
            onTap: _onSubmitted,
          )
        : typed.runes.length > _maxLength
        ? SectionRow(
            key: const Key('directory.tooLong'),
            leading: const Icon(Icons.error_outline),
            title: texts.directoryTooLong,
          )
        : SectionRow(
            key: const Key('directory.search'),
            leading: const Icon(Icons.search),
            title: texts.directorySearchFor(typed),
            opens: false,
            onTap: _onSubmitted,
          );
    return Padding(
      padding: EdgeInsets.fromLTRB(
        Gaps.l,
        0,
        Gaps.l,
        MediaQuery.paddingOf(context).bottom,
      ),
      child: Section(children: [row]),
    );
  }

  /// The interests and the tag.
  Widget _narrow(BuildContext context) => CategoriesValue(
    known: widget.categories,
    builder: (context, categories) {
      final texts = DirectoryLocalizations.of(context);
      final tag = _tag;
      if (tag == null && categories == null) return const SizedBox.shrink();
      return Padding(
        padding: const EdgeInsets.only(bottom: Gaps.s),
        child: ChipLine(
          children: [
            if (tag != null)
              TagChip(
                key: const Key('directory.tag'),
                label: texts.directoryTag(tag),
                offLabel: texts.directoryTagOff,
                onOff: _onTagOff,
              ),
            if (categories != null) ...[
              DirectoryChip(
                key: const Key('directory.all'),
                label: texts.directoryAll,
                selected: _category == null,
                onTap: () => _onCategory(null),
              ),
              for (final category in categories)
                DirectoryChip(
                  key: Key('directory.category.${category.key}'),
                  label: categoryName(context, category),
                  selected: category.key == _category,
                  onTap: () => _onCategory(category.key),
                ),
            ],
          ],
        ),
      );
    },
  );

  List<Widget> _results(
    BuildContext context,
    Map<String, CommunityView> communities,
  ) {
    final cards = _search.cards;
    if (cards.isEmpty) {
      return [
        SliverFillRemaining(hasScrollBody: false, child: _nothing(context)),
      ];
    }
    return [
      SliverList.separated(
        // The end is one of the rows, so that it is there only once the user
        // comes near it.
        itemCount: cards.length + 1,
        itemBuilder: (context, index) {
          if (index == cards.length) return _End(search: _search);
          final card = cards[index];
          final community = communities[card.communityId];
          return DirectoryCardRow(
            key: Key('directory.card.${card.communityId}'),
            card: card,
            community: community,
            onTap: () => openPage<void>(
              context,
              community?.state is CommunityState_Member
                  ? CommunityPage(communityId: card.communityId)
                  : CommunityPreviewPage.ofCard(card),
            ),
          );
        },
        separatorBuilder: (context, index) => index == cards.length - 1
            ? const SizedBox.shrink()
            : const ListRowDivider(),
      ),
    ];
  }

  /// The page while there is no community on it.
  Widget _nothing(BuildContext context) {
    final texts = DirectoryLocalizations.of(context);
    if (_search.error case final error?) {
      return PageError(
        error: error,
        text: directoryErrorText(context, error),
        onRetry: _search.more,
      );
    }
    if (_search.loading) return const PageLoading();
    return _search.paused
        ? PagePlaceholder(
            icon: Icons.travel_explore,
            title: texts.directoryNotFinished,
            action: _GoOn(search: _search),
          )
        : PagePlaceholder(
            icon: Icons.search_off,
            title: texts.directoryNone,
            text: texts.directoryNoneText,
          );
  }
}

/// What a search in the directory failed with.
String directoryErrorText(BuildContext context, UsirError error) =>
    error.code == UsirErrorCodes.directoryUnavailable
    ? DirectoryLocalizations.of(context).directoryUnavailable
    : errorText(context, error);

/// The end of the communities found so far. It gets the next ones as soon as
/// the user comes near it.
class _End extends StatelessWidget {
  const _End({required this.search});

  final DirectorySearch search;

  @override
  Widget build(BuildContext context) {
    final error = search.error;
    if (!search.finished &&
        !search.paused &&
        !search.loading &&
        error == null) {
      // Not while the page is being built.
      WidgetsBinding.instance.addPostFrameCallback((_) => search.more());
    }
    return SafeArea(
      top: false,
      child: Padding(
        padding: const EdgeInsets.all(Gaps.l),
        child: error != null
            ? ErrorNotice(
                error: error,
                text: directoryErrorText(context, error),
                actions: [
                  UsirButton(
                    key: const Key('directory.retry'),
                    label: CommonLocalizations.of(context).commonRetry,
                    rank: ButtonRank.plain,
                    expand: false,
                    onPressed: search.more,
                  ),
                ],
              )
            : search.paused
            ? Center(child: _GoOn(search: search))
            : search.finished
            ? const SizedBox.shrink()
            : const SizedBox(height: 64, child: PageLoading()),
      ),
    );
  }
}

/// Goes on with a search that has paused.
class _GoOn extends StatelessWidget {
  const _GoOn({required this.search});

  final DirectorySearch search;

  @override
  Widget build(BuildContext context) => UsirButton(
    key: const Key('directory.goOn'),
    label: DirectoryLocalizations.of(context).directoryGoOn,
    rank: ButtonRank.secondary,
    expand: false,
    onPressed: search.more,
  );
}
