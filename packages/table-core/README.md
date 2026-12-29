# montrs-table-core

Headless table state and row models with stable column/row IDs.

No rendering: it owns sorting, filtering, pagination, grouping, selection, and
expansion, and hands you the rows to draw. Column and row identity is explicit
(`ColumnId`, `Row::id`), so React/Leptos keys never shift when data changes.

## Building a table

```rust
use montrs_table_core::{ColumnDef, Row, SortDirection, Table};

let columns = vec![ColumnDef::<String>::new("name", "Name")];
let mut table = Table::new(vec![Row { id: "1".into(), value: "Ada".into() }]);
table.sort_by("name".into(), SortDirection::Ascending, |a, b| a.cmp(b));
let rows = table.visible_rows();
```

## Pieces

- `ColumnDef<T>` — id, header, accessor, sorting/filtering functions, sizing,
  pinning and resizing flags.
- `TableState` — sorting, filters, pagination, grouping, selection.
- `RowModel<T>` — core → filtered → sorted → paginated pipeline, rebuilt from
  state.
- `ServerSideMode` — marks a table whose rows come from the server, so client
  models skip the local pipeline.
