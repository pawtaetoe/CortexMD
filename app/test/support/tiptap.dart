// Builders for md-codec's document JSON (Tiptap nodes), for editor tests.
Map<String, Object?> text(String value, [List<String> marks = const []]) => {
  'type': 'text',
  'text': value,
  if (marks.isNotEmpty)
    'marks': [
      for (final mark in marks) {'type': mark},
    ],
};

Map<String, Object?> p(String value) => {
  'type': 'paragraph',
  if (value.isNotEmpty) 'content': [text(value)],
};

Map<String, Object?> node(String type, List<Object?> content, [Map<String, Object?>? attrs]) => {
  'type': type,
  'attrs': ?attrs,
  'content': content,
};

// Markdown nested past what md-codec lays out, which it saves as it is.
Map<String, Object?> sourceBlock(String value) =>
    node('codeBlock', [text(value)], {'language': null, 'source': true});

Map<String, Object?> doc(List<Object?> content) => {'type': 'doc', 'content': content};

Map<String, Object?> bullets(List<List<Object?>> items) =>
    node('bulletList', [for (final item in items) node('listItem', item)]);
