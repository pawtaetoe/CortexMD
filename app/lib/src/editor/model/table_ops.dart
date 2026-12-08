// A table node's rows and columns changed, as md-codec reads tables: rows of header or
// body cells, each holding one paragraph. Every change returns a new node.

typedef Node = Map<String, Object?>;

List<Node> _rows(Node table) => [
  for (final row in (table['content'] as List?) ?? const []) (row as Map).cast<String, Object?>(),
];

List<Node> _cells(Node row) => [
  for (final cell in (row['content'] as List?) ?? const []) (cell as Map).cast<String, Object?>(),
];

Node _cell(String type, [List<Object?>? content]) => {
  'type': type,
  'content': [
    {'type': 'paragraph', 'content': ?content},
  ],
};

Node _row(List<Node> cells) => {'type': 'tableRow', 'content': cells};

Node _table(Node table, List<Node> rows) => {...table, 'content': rows};

// A table of `rows` by `columns`, its first row headers.
Node newTable(int rows, int columns) => {
  'type': 'table',
  'content': [
    for (var row = 0; row < rows; row++)
      _row([
        for (var column = 0; column < columns; column++)
          _cell(row == 0 ? 'tableHeader' : 'tableCell'),
      ]),
  ],
};

int rowCount(Node table) => _rows(table).length;

int columnCount(Node table) => _rows(table).fold(0, (most, row) {
  final count = _cells(row).length;
  return count > most ? count : most;
});

bool isHeader(Node table, int row, int column) {
  final cells = _cells(_rows(table)[row]);
  return column < cells.length && cells[column]['type'] == 'tableHeader';
}

// The inline content of a cell's paragraph.
List<Object?>? cellContent(Node table, int row, int column) {
  final cells = _cells(_rows(table)[row]);
  if (column >= cells.length) return null;
  final paragraph = (cells[column]['content'] as List?)?.firstOrNull;
  return paragraph is Map ? paragraph['content'] as List? : null;
}

Node setCell(Node table, int row, int column, List<Object?>? content) {
  final rows = _rows(table);
  final cells = _cells(rows[row]);
  while (cells.length <= column) {
    cells.add(_cell('tableCell'));
  }
  cells[column] = {
    ...cells[column],
    'content': [
      {'type': 'paragraph', 'content': ?(content == null || content.isEmpty ? null : content)},
    ],
  };
  rows[row] = {...rows[row], 'content': cells};
  return _table(table, rows);
}

// Each column's width in pixels as its first-row cell keeps it (md-codec's `colwidth`, the
// `<!-- column-widths: … -->` comment), null where none is set.
List<double?> columnWidths(Node table) {
  final rows = _rows(table);
  final first = rows.isEmpty ? const <Node>[] : _cells(rows.first);
  return [
    for (var column = 0; column < columnCount(table); column++)
      column < first.length
          ? (((first[column]['attrs'] as Map?)?['colwidth'] as List?)?.firstOrNull as num?)
                ?.toDouble()
          : null,
  ];
}

// Column `column` `width` pixels wide, kept on its cell in every row as md-codec reads it.
Node setColumnWidth(Node table, int column, double width) => _table(table, [
  for (final row in _rows(table))
    () {
      final cells = _cells(row);
      if (column < cells.length) {
        final attrs = (cells[column]['attrs'] as Map?)?.cast<String, Object?>();
        cells[column] = {
          ...cells[column],
          'attrs': {
            ...?attrs,
            'colwidth': [width.round()],
          },
        };
      }
      return {...row, 'content': cells};
    }(),
]);

// A body row of empty cells at `at`.
Node addRow(Node table, int at) {
  final rows = _rows(table)
    ..insert(at, _row([for (var c = 0; c < columnCount(table); c++) _cell('tableCell')]));
  return _table(table, rows);
}

// Takes row `at` out, keeping one row at least.
Node removeRow(Node table, int at) {
  final rows = _rows(table);
  if (rows.length <= 1) return table;
  return _table(table, rows..removeAt(at));
}

// An empty column at `at`, a header in a header row.
Node addColumn(Node table, int at) => _table(table, [
  for (final row in _rows(table))
    () {
      final cells = _cells(row);
      final type = cells.isNotEmpty && cells.first['type'] == 'tableHeader'
          ? 'tableHeader'
          : 'tableCell';
      return {...row, 'content': cells..insert(at.clamp(0, cells.length), _cell(type))};
    }(),
]);

// Takes column `at` out, keeping one column at least.
Node removeColumn(Node table, int at) {
  if (columnCount(table) <= 1) return table;
  return _table(table, [
    for (final row in _rows(table))
      () {
        final cells = _cells(row);
        if (at < cells.length) cells.removeAt(at);
        return {...row, 'content': cells};
      }(),
  ]);
}
