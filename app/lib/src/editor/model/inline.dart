// A block's inline content: text with marks, and inline atoms (page links, inline math,
// hard breaks) each standing on one character, so offsets match the TextField's text.
import 'package:flutter/foundation.dart';

// Where an inline atom sits in the text: U+FFFC, or a newline for a hard break.
const atomChar = '￼';
const _hardBreak = 'hardBreak';

// Whether `url` is a web or mail address, the only links the app makes and opens.
bool isWebLink(String url) =>
    const {'http', 'https', 'mailto'}.contains(Uri.tryParse(url)?.scheme.toLowerCase());

// A Tiptap mark: `bold`, `italic`, `strike`, `code`, `underline`, `link` (href, title),
// `reviewHighlight` (commentId), `plainLink` (source of a link, image or definition), or another kind kept as read.
@immutable
class Mark {
  const Mark(this.type, [this.attrs]);

  factory Mark.fromJson(Map<String, Object?> json) =>
      Mark(json['type']! as String, (json['attrs'] as Map?)?.cast<String, Object?>());

  static const bold = Mark('bold');
  static const italic = Mark('italic');
  static const strike = Mark('strike');
  static const underline = Mark('underline');
  static const code = Mark('code');

  final String type;
  final Map<String, Object?>? attrs;

  // md-codec's registration order (serialize.rs `mark_rank`), so equal sets compare equal.
  int get rank => switch (type) {
    'link' => 0,
    'bold' => 1,
    'code' => 2,
    'italic' => 3,
    'strike' => 4,
    'underline' => 5,
    'reviewHighlight' => 6,
    _ => 7,
  };

  // Text typed right after this mark takes it too, except links and review anchors.
  bool get inclusive => !const {'link', 'plainLink', 'reviewHighlight'}.contains(type);

  Map<String, Object?> toJson() => {'type': type, 'attrs': ?attrs};

  @override
  bool operator ==(Object other) =>
      other is Mark && other.type == type && mapEquals(other.attrs, attrs);

  @override
  int get hashCode => Object.hash(type, attrs?['href'], attrs?['commentId']);
}

List<Mark> _sorted(Iterable<Mark> marks) => marks.toList()..sort((a, b) => a.rank - b.rank);

// What follows the text of the link `mark`. Mirrors md-codec's `link_destination`.
String _linkEnd(Mark mark) {
  final href = mark.attrs?['href'] as String? ?? '';
  final title = mark.attrs?['title'] as String? ?? '';
  final bare = !RegExp(r'^<|[\s\x00-\x1f()]').hasMatch(href);
  final address = bare ? _escaped(href, '') : '<${_escaped(href, '<>')}>';
  return title.isEmpty ? ']($address)' : ']($address "${_escaped(title, '"')}")';
}

// `text` with `delimiters`, and each `\` the parser would drop, escaped.
String _escaped(String text, String delimiters) => text.replaceAllMapped(
  RegExp(r'''[<>"]|\\(?=[!-/:-@\[-`{-~]|$)'''),
  (match) => match[0] == r'\' || delimiters.contains(match[0]!) ? '\\${match[0]}' : match[0]!,
);

// A run of text sharing marks, or one atom (`atom` is its node without marks).
@immutable
class InlineRun {
  const InlineRun(this.text, this.marks, [this.atom]);

  final String text;
  final List<Mark> marks;
  final Map<String, Object?>? atom;

  // The link this is part of, if its address is not its text.
  Mark? get link => marks
      .where((mark) => mark.type == 'link')
      .where((mark) => mark.attrs?['title'] != null || mark.attrs?['href'] != text)
      .firstOrNull;

  // An atom as its Markdown; text as it is.
  String get markdown {
    final attrs = atom?['attrs'] as Map? ?? const {};
    return switch (atom?['type']) {
      'wikilink' => switch (attrs['alias']) {
        final String alias when alias.isNotEmpty => '[[${attrs['target']}|$alias]]',
        _ => '[[${attrs['target']}]]',
      },
      'inlineMath' => '\$${attrs['latex']}\$',
      _ => text,
    };
  }

  // As it reads: a page link as its name, an equation as its source.
  String get words {
    final attrs = atom?['attrs'] as Map? ?? const {};
    return switch (atom?['type']) {
      'wikilink' => switch (attrs['alias']) {
        final String alias when alias.isNotEmpty => alias,
        _ => '${attrs['target']}',
      },
      'inlineMath' => '${attrs['latex']}',
      _ => text,
    };
  }

  bool _joins(InlineRun next) => atom == null && next.atom == null && listEquals(marks, next.marks);

  @override
  bool operator ==(Object other) =>
      other is InlineRun &&
      other.text == text &&
      listEquals(other.marks, marks) &&
      mapEquals(other.atom, atom);

  @override
  int get hashCode => Object.hash(text, Object.hashAll(marks), atom?.length);
}

@immutable
class Inline {
  // Joins neighbouring text runs with the same marks and drops empty ones.
  Inline(Iterable<InlineRun> runs) : runs = List.unmodifiable(_normalized(runs));

  Inline.plain(String text) : this([InlineRun(text, const [])]);

  static final empty = Inline(const []);

  // Tiptap inline nodes; anything but text is kept whole as an atom.
  factory Inline.fromJson(List<Object?>? content) {
    if (content == null) return empty;
    final runs = <InlineRun>[];
    for (final raw in content) {
      final node = (raw! as Map).cast<String, Object?>();
      final marks = _sorted([
        for (final mark in (node['marks'] as List?) ?? const [])
          Mark.fromJson((mark as Map).cast<String, Object?>()),
      ]);
      if (node['type'] == 'text') {
        runs.add(InlineRun(node['text'] as String? ?? '', marks));
      } else {
        final atom = {...node}..remove('marks');
        runs.add(InlineRun(node['type'] == _hardBreak ? '\n' : atomChar, marks, atom));
      }
    }
    return Inline(runs);
  }

  final List<InlineRun> runs;

  late final String text = runs.map((run) => run.text).join();

  int get length => text.length;

  // The text as code holds it: with page links, web links and equations as their Markdown,
  // which plain text would drop.
  late final String asCode = _asCode();

  String _asCode() {
    final out = StringBuffer();
    Mark? open;
    for (final run in runs) {
      final link = run.link;
      if (link != open) {
        if (open != null) out.write(_linkEnd(open));
        if (link != null) out.write('[');
        open = link;
      }
      out.write(run.markdown);
    }
    if (open != null) out.write(_linkEnd(open));
    return out.toString();
  }

  bool get isEmpty => runs.isEmpty;

  static List<InlineRun> _normalized(Iterable<InlineRun> runs) {
    final out = <InlineRun>[];
    for (final run in runs) {
      if (run.text.isEmpty) continue;
      if (out.isNotEmpty && out.last._joins(run)) {
        out.last = InlineRun(out.last.text + run.text, run.marks);
      } else {
        out.add(run);
      }
    }
    return out;
  }

  List<Map<String, Object?>> toJson() => [
    for (final run in runs)
      if (run.atom case final atom?)
        {
          ...atom,
          if (run.marks.isNotEmpty) 'marks': [for (final mark in run.marks) mark.toJson()],
        }
      else
        {
          'type': 'text',
          'text': run.text,
          if (run.marks.isNotEmpty) 'marks': [for (final mark in run.marks) mark.toJson()],
        },
  ];

  // The runs within [start, end), cut at the ends.
  Inline slice(int start, [int? end]) {
    final stop = end ?? length;
    if (start <= 0 && stop >= length) return this;
    final out = <InlineRun>[];
    var at = 0;
    for (final run in runs) {
      final next = at + run.text.length;
      final from = start > at ? start - at : 0;
      final to = stop < next ? stop - at : run.text.length;
      if (from < to) {
        out.add(run.atom == null ? InlineRun(run.text.substring(from, to), run.marks) : run);
      }
      at = next;
      if (at >= stop) break;
    }
    return Inline(out);
  }

  Inline operator +(Inline other) => Inline([...runs, ...other.runs]);

  // `inserted` in place of [start, end), with `marks`; stray atom characters are dropped,
  // as only an atom node may stand on one.
  Inline replace(int start, int end, String inserted, List<Mark> marks) => Inline([
    ...slice(0, start).runs,
    InlineRun(inserted.replaceAll(atomChar, ''), _sorted(marks)),
    ...slice(end).runs,
  ]);

  // `other` in place of [start, end).
  Inline splice(int start, int end, Inline other) =>
      Inline([...slice(0, start).runs, ...other.runs, ...slice(end).runs]);

  InlineRun? _runAt(int offset) {
    var at = 0;
    for (final run in runs) {
      final next = at + run.text.length;
      if (offset >= at && offset < next) return run;
      at = next;
    }
    return null;
  }

  // The marks text typed at `offset` takes: the character before's (the first one's at the
  // start), less links and review anchors.
  List<Mark> marksAt(int offset) {
    final run = _runAt(offset > 0 ? offset - 1 : 0);
    if (run == null) return const [];
    return [
      for (final mark in run.marks)
        if (mark.inclusive) mark,
    ];
  }

  // The web or mail link on the character at `offset`, with the run it covers there.
  ({String url, int start, int end})? webLinkAt(int offset) {
    var at = 0;
    for (final run in runs) {
      final next = at + run.text.length;
      if (offset >= at && offset < next) {
        final url = _webLinkOf(run);
        return url == null ? null : (url: url, start: at, end: next);
      }
      at = next;
    }
    return null;
  }

  bool get hasWebLink => runs.any((run) => _webLinkOf(run) != null);

  static String? _webLinkOf(InlineRun run) {
    for (final mark in run.marks) {
      if (mark.type != 'link') continue;
      final url = mark.attrs?['href'] as String? ?? '';
      return isWebLink(url) ? url : null;
    }
    return null;
  }

  // Whether every character in [start, end) has a mark of `type`.
  bool hasMark(int start, int end, String type) {
    if (start >= end) return false;
    var at = 0;
    for (final run in runs) {
      final next = at + run.text.length;
      if (next > start && at < end && !run.marks.any((mark) => mark.type == type)) return false;
      at = next;
    }
    return true;
  }

  // `mark` added to [start, end), or every mark of its type taken off it when `remove`.
  Inline withMark(int start, int end, Mark mark, {required bool remove}) {
    final middle = slice(start, end).runs.map((run) {
      final kept = run.marks.where((m) => m.type != mark.type);
      return InlineRun(run.text, remove ? kept.toList() : _sorted([...kept, mark]), run.atom);
    });
    return Inline([...slice(0, start).runs, ...middle, ...slice(end).runs]);
  }

  // Atoms by the offset they stand on.
  Map<int, InlineRun> get atoms {
    final out = <int, InlineRun>{};
    var at = 0;
    for (final run in runs) {
      if (run.atom != null) out[at] = run;
      at += run.text.length;
    }
    return out;
  }

  @override
  bool operator ==(Object other) => other is Inline && listEquals(other.runs, runs);

  @override
  int get hashCode => Object.hashAll(runs);
}
