// A page's saved views (docs/01 §1, Saved Views): `<page>.views.yaml` beside the page, read
// leniently, so a hand edit CortexMD doesn't understand only leaves a plain warning, and
// written back in one canonical form.

use serde_norway::{Mapping, Value};

use crate::notes::calendar::is_date;
use crate::notes::property_defs::{PropertyDef, properties_value, read_properties, same_name};
use crate::notes::yaml::{YamlError, read_yaml};

// The comment every written file starts with, so a person opening it knows what it is.
const HEADER: &str = "# Saved views of the page beside this file, shown as tabs above its sub-pages.\n\
# Each has a name, a layout (table, kanban, gallery, list or calendar), and optionally filter,\n\
# sort, show (the properties shown), group (kanban columns or list sections) and date (the\n\
# date property a calendar places pages by).\n\
# Properties, when any, are the sub-pages' own: each frontmatter key's name, its type (text,\n\
# number, select, multi-select, date, checkbox or url) and a select's choices.\n";
const VIEWS: &str = "views";
const PROPERTIES: &str = "properties";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewLayout {
    #[default]
    Table,
    Kanban,
    Gallery,
    List,
    Calendar,
}

impl ViewLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            ViewLayout::Table => "table",
            ViewLayout::Kanban => "kanban",
            ViewLayout::Gallery => "gallery",
            ViewLayout::List => "list",
            ViewLayout::Calendar => "calendar",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "table" => Some(ViewLayout::Table),
            "kanban" | "board" => Some(ViewLayout::Kanban),
            "gallery" => Some(ViewLayout::Gallery),
            "list" => Some(ViewLayout::List),
            "calendar" => Some(ViewLayout::Calendar),
            _ => None,
        }
    }
}

// What a filter keeps a sub-page for; values are compared as text, any case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    Is(String),
    IsNot(String),
    Contains(String),
    IsEmpty,
    IsNotEmpty,
    // A date property before or after a `YYYY-MM-DD` day.
    Before(String),
    After(String),
    Checked,
    Unchecked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewFilter {
    pub property: String,
    pub condition: Condition,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSort {
    pub property: String,
    pub descending: bool,
}

// One saved view; `show` None shows the layout's default properties (every one in a table,
// none elsewhere), `group` None groups a kanban by status, and `date` None puts a calendar on
// the first date property. Each layout keeps the other's, so switching back finds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedView {
    pub name: String,
    pub layout: ViewLayout,
    pub filters: Vec<ViewFilter>,
    pub sorts: Vec<ViewSort>,
    pub show: Option<Vec<String>>,
    pub group: Option<String>,
    pub date: Option<String>,
}

// What a views file holds, and what in it was left out, in plain words. `damaged` when the
// file, or its whole list of views or properties, couldn't be read, so writing it back from
// this read would lose them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewsFile {
    pub views: Vec<SavedView>,
    pub properties: Vec<PropertyDef>,
    pub warnings: Vec<String>,
    pub damaged: bool,
}

// A view's keys as the file spells them.
const NAME: &str = "name";
const LAYOUT: &str = "layout";
const FILTER: &str = "filter";
const SORT: &str = "sort";
const SHOW: &str = "show";
const GROUP: &str = "group";
const DATE: &str = "date";
const PROPERTY: &str = "property";
const ORDER: &str = "order";
const VIEW_KEYS: [&str; 7] = [NAME, LAYOUT, FILTER, SORT, SHOW, GROUP, DATE];
// A filter's condition keys, one per filter.
const IS: &str = "is";
const IS_NOT: &str = "is not";
const CONTAINS: &str = "contains";
const IS_EMPTY: &str = "is empty";
const BEFORE: &str = "before";
const AFTER: &str = "after";
const CHECKED: &str = "checked";
const CONDITIONS: [&str; 7] = [IS, IS_NOT, CONTAINS, IS_EMPTY, BEFORE, AFTER, CHECKED];

// Reads views file `file` (its name, for the warnings) from `text`. Never fails: whatever
// can't be read is left out with a warning, and a view without a usable name gets one.
pub fn read_views(text: &str, file: &str) -> ViewsFile {
    let mut read = ViewsFile::default();
    if text.trim().is_empty() {
        return read;
    }
    let top = match read_yaml::<Value>(text) {
        Ok(value) => value,
        Err(error @ YamlError::TooMuch) => {
            read.warnings
                .push(format!("{file} {error}, so its views can’t be read."));
            read.damaged = true;
            return read;
        }
        Err(YamlError::Invalid(error)) => {
            let line = error
                .location()
                .map(|at| format!(" (line {})", at.line()))
                .unwrap_or_default();
            read.warnings.push(format!(
                "{file} isn’t valid YAML{line}, so its views can’t be read."
            ));
            read.damaged = true;
            return read;
        }
    };
    let properties = top.get(PROPERTIES);
    if let Some(properties) = properties {
        read.damaged = !properties.is_null() && !properties.is_sequence();
        let mut warn = |words: String| read.warnings.push(format!("{file}: {words}"));
        read.properties = read_properties(properties, &mut warn);
    }
    // A file of properties alone has no views to read.
    let views = match top.get(VIEWS) {
        None | Some(Value::Null) if properties.is_some() => &[][..],
        views => match views.and_then(Value::as_sequence) {
            Some(items) => items.as_slice(),
            None => {
                read.warnings.push(format!(
                    "{file} has no list of views under “views:”, so none can be read."
                ));
                read.damaged = true;
                return read;
            }
        },
    };
    if let Some(top) = top.as_mapping() {
        let known = |key: &Value| matches!(key.as_str(), Some(VIEWS | PROPERTIES));
        for key in top.keys().filter(|key| !known(key)) {
            read.warnings.push(format!(
                "{file} has “{}”, which CortexMD doesn’t know, so it is left out.",
                key_text(key)
            ));
        }
    }
    for (at, item) in views.iter().enumerate() {
        let mut warn = |words: String| read.warnings.push(format!("{file}: {words}"));
        let Some(fields) = item.as_mapping() else {
            warn(format!(
                "view {} isn’t a set of keys, so it is left out.",
                at + 1
            ));
            continue;
        };
        let view = read_view(fields, at, &mut warn);
        read.views.push(view);
    }
    let names: Vec<String> = read.views.iter().map(|view| view.name.clone()).collect();
    for (at, name) in names.iter().enumerate() {
        if names[..at].iter().any(|earlier| same_name(earlier, name)) {
            let unique = unique_name(name, &read.views);
            read.warnings.push(format!(
                "{file}: two views are called “{name}”; the second shows as “{unique}”."
            ));
            read.views[at].name = unique;
        }
    }
    read
}

fn read_view(fields: &Mapping, at: usize, warn: &mut impl FnMut(String)) -> SavedView {
    let name = match fields.get(NAME).map(scalar_text) {
        Some(Some(name)) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => {
            let name = format!("View {}", at + 1);
            warn(format!(
                "view {} has no name, so it shows as “{name}”.",
                at + 1
            ));
            name
        }
    };
    let mut view = SavedView {
        name,
        ..SavedView::default()
    };
    let named = view.name.clone();
    let mut warn = |words: String| warn(format!("in “{named}”, {words}"));
    for key in fields.keys() {
        if !key.as_str().is_some_and(|key| VIEW_KEYS.contains(&key)) {
            warn(format!(
                "“{}” isn’t something CortexMD knows, so it is left out.",
                key_text(key)
            ));
        }
    }
    if let Some(layout) = fields.get(LAYOUT) {
        match scalar_text(layout).as_deref().and_then(ViewLayout::parse) {
            Some(layout) => view.layout = layout,
            None => warn(format!(
                "the layout “{}” isn’t table, kanban, gallery, list or calendar, so it shows as a table.",
                value_text(layout)
            )),
        }
    }
    if let Some(filters) = fields.get(FILTER) {
        view.filters = list_of(filters, FILTER, &mut warn)
            .iter()
            .filter_map(|item| read_filter(item, &mut warn))
            .collect();
    }
    if let Some(sorts) = fields.get(SORT) {
        view.sorts = list_of(sorts, SORT, &mut warn)
            .iter()
            .filter_map(|item| read_sort(item, &mut warn))
            .collect();
    }
    if let Some(show) = fields.get(SHOW) {
        view.show = Some(
            list_of(show, SHOW, &mut warn)
                .iter()
                .filter_map(|item| {
                    let key = scalar_text(item).filter(|key| !key.trim().is_empty());
                    if key.is_none() {
                        warn("a property under “show” isn’t a name, so it is left out.".into());
                    }
                    key.map(|key| key.trim().to_owned())
                })
                .collect(),
        );
    }
    view.group = property_name(fields, GROUP, &mut warn);
    view.date = property_name(fields, DATE, &mut warn);
    // Files written before `date` kept a calendar's date property in `group`.
    if view.layout == ViewLayout::Calendar && view.date.is_none() {
        view.date = view.group.take();
    }
    view
}

// The property named under `key`, if any.
fn property_name(fields: &Mapping, key: &str, warn: &mut impl FnMut(String)) -> Option<String> {
    let value = fields.get(key)?;
    let name = scalar_text(value).filter(|name| !name.trim().is_empty());
    if name.is_none() {
        warn(format!("“{key}” isn’t a property name, so it is left out."));
    }
    name.map(|name| name.trim().to_owned())
}

// A list under `key`; one value alone counts as a list of one.
fn list_of<'v>(value: &'v Value, key: &str, warn: &mut impl FnMut(String)) -> Vec<&'v Value> {
    match value {
        Value::Sequence(items) => items.iter().collect(),
        Value::Null => Vec::new(),
        Value::Mapping(_) | Value::String(_) => vec![value],
        _ => {
            warn(format!("“{key}” isn’t a list, so it is left out."));
            Vec::new()
        }
    }
}

fn read_filter(item: &Value, warn: &mut impl FnMut(String)) -> Option<ViewFilter> {
    let Some(fields) = item.as_mapping() else {
        warn("a filter isn’t a property with a condition, so it is left out.".into());
        return None;
    };
    let Some(property) = fields.get(PROPERTY).and_then(scalar_text) else {
        warn("a filter names no property, so it is left out.".into());
        return None;
    };
    let property = property.trim().to_owned();
    let conditions: Vec<(&str, &Value)> = fields
        .iter()
        .filter_map(|(key, value)| {
            let key = key.as_str()?;
            CONDITIONS.contains(&key).then_some((key, value))
        })
        .collect();
    let &[(key, value)] = conditions.as_slice() else {
        warn(format!(
            "the filter on “{property}” needs one condition (is, is not, contains, is empty, \
             before, after or checked), so it is left out."
        ));
        return None;
    };
    let text = scalar_text(value);
    let condition = match (key, value, text) {
        (IS, _, Some(text)) => Condition::Is(text),
        (IS_NOT, _, Some(text)) => Condition::IsNot(text),
        (CONTAINS, _, Some(text)) => Condition::Contains(text),
        (IS_EMPTY, Value::Bool(true), _) => Condition::IsEmpty,
        (IS_EMPTY, Value::Bool(false), _) => Condition::IsNotEmpty,
        (CHECKED, Value::Bool(true), _) => Condition::Checked,
        (CHECKED, Value::Bool(false), _) => Condition::Unchecked,
        (BEFORE, _, Some(day)) if is_date(day.trim()) => Condition::Before(day.trim().to_owned()),
        (AFTER, _, Some(day)) if is_date(day.trim()) => Condition::After(day.trim().to_owned()),
        (BEFORE | AFTER, _, _) => {
            warn(format!(
                "the filter on “{property}” needs a day as YYYY-MM-DD after “{key}”, so it is \
                 left out."
            ));
            return None;
        }
        (IS_EMPTY | CHECKED, _, _) => {
            warn(format!(
                "the filter on “{property}” needs true or false after “{key}”, so it is left out."
            ));
            return None;
        }
        _ => {
            warn(format!(
                "the filter on “{property}” needs a value after “{key}”, so it is left out."
            ));
            return None;
        }
    };
    Some(ViewFilter {
        property,
        condition,
    })
}

fn read_sort(item: &Value, warn: &mut impl FnMut(String)) -> Option<ViewSort> {
    // `- status` sorts ascending, as `- property: status` does.
    if let Some(property) = scalar_text(item) {
        return Some(ViewSort {
            property: property.trim().to_owned(),
            descending: false,
        });
    }
    let fields = item.as_mapping();
    let Some(property) = fields.and_then(|fields| fields.get(PROPERTY)?.as_str()) else {
        warn("a sort names no property, so it is left out.".into());
        return None;
    };
    let order = fields.and_then(|fields| fields.get(ORDER)).map(scalar_text);
    let descending = match order.flatten().as_deref().map(str::trim) {
        None | Some("ascending") => false,
        Some("descending") => true,
        Some(other) => {
            warn(format!(
                "the sort on “{property}” has order “{other}”, not ascending or descending, so \
                 it sorts ascending."
            ));
            false
        }
    };
    Some(ViewSort {
        property: property.trim().to_owned(),
        descending,
    })
}

// The file's text for `views` and `properties`, in the canonical form the reader takes back
// as it was. `views:` is always written, so an older app reads a file of properties alone.
pub fn views_yaml(views: &[SavedView], properties: &[PropertyDef]) -> String {
    let items: Vec<Value> = views.iter().map(view_value).collect();
    let mut top = Mapping::new();
    top.insert(VIEWS.into(), Value::Sequence(items));
    if !properties.is_empty() {
        top.insert(PROPERTIES.into(), properties_value(properties));
    }
    let body = serde_norway::to_string(&Value::Mapping(top)).unwrap_or_default();
    format!("{HEADER}{body}")
}

// One view as the file writes it.
pub fn view_value(view: &SavedView) -> Value {
    let mut fields = Mapping::new();
    fields.insert(NAME.into(), view.name.clone().into());
    fields.insert(LAYOUT.into(), view.layout.as_str().into());
    if !view.filters.is_empty() {
        let filters = view.filters.iter().map(filter_value).collect();
        fields.insert(FILTER.into(), Value::Sequence(filters));
    }
    if !view.sorts.is_empty() {
        let sorts = view.sorts.iter().map(sort_value).collect();
        fields.insert(SORT.into(), Value::Sequence(sorts));
    }
    if let Some(show) = &view.show {
        let keys = show.iter().map(|key| Value::from(key.clone())).collect();
        fields.insert(SHOW.into(), Value::Sequence(keys));
    }
    if let Some(group) = &view.group {
        fields.insert(GROUP.into(), group.clone().into());
    }
    if let Some(date) = &view.date {
        fields.insert(DATE.into(), date.clone().into());
    }
    Value::Mapping(fields)
}

fn filter_value(filter: &ViewFilter) -> Value {
    let (key, value): (&str, Value) = match &filter.condition {
        Condition::Is(text) => (IS, text.clone().into()),
        Condition::IsNot(text) => (IS_NOT, text.clone().into()),
        Condition::Contains(text) => (CONTAINS, text.clone().into()),
        Condition::IsEmpty => (IS_EMPTY, true.into()),
        Condition::IsNotEmpty => (IS_EMPTY, false.into()),
        Condition::Before(day) => (BEFORE, day.clone().into()),
        Condition::After(day) => (AFTER, day.clone().into()),
        Condition::Checked => (CHECKED, true.into()),
        Condition::Unchecked => (CHECKED, false.into()),
    };
    let mut fields = Mapping::new();
    fields.insert(PROPERTY.into(), filter.property.clone().into());
    fields.insert(key.into(), value);
    Value::Mapping(fields)
}

fn sort_value(sort: &ViewSort) -> Value {
    let mut fields = Mapping::new();
    fields.insert(PROPERTY.into(), sort.property.clone().into());
    let order = if sort.descending {
        "descending"
    } else {
        "ascending"
    };
    fields.insert(ORDER.into(), order.into());
    Value::Mapping(fields)
}

// Why `views` can't be saved, if they can't: each needs a name of its own.
pub fn views_problem(views: &[SavedView]) -> Option<&'static str> {
    for (at, view) in views.iter().enumerate() {
        if view.name.trim().is_empty() {
            return Some("Give the view a name.");
        }
        if views[..at]
            .iter()
            .any(|earlier| same_name(&earlier.name, &view.name))
        {
            return Some("Another view already has that name.");
        }
    }
    None
}

// `name` numbered past every view's name: "Board 2", "Board 3", …
fn unique_name(name: &str, views: &[SavedView]) -> String {
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|candidate| !views.iter().any(|view| same_name(&view.name, candidate)))
        .unwrap_or_else(|| name.to_owned())
}

// A scalar as text: strings as they are, numbers and yes/no as written.
fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn value_text(value: &Value) -> String {
    scalar_text(value).unwrap_or_else(|| "that value".to_owned())
}

fn key_text(key: &Value) -> String {
    scalar_text(key).unwrap_or_else(|| "a key".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "projects.views.yaml";

    fn read(text: &str) -> ViewsFile {
        read_views(text, FILE)
    }

    #[test]
    fn reads_every_part_of_a_view() {
        let read = read(
            "views:\n\
             - name: Board\n  layout: kanban\n  group: owner\n  filter:\n\
             \x20 - property: status\n    is not: archived\n\
             \x20 - property: due\n    before: 2027-01-01\n\
             \x20 - property: done\n    checked: false\n\
             \x20 - property: owner\n    is empty: false\n\
             \x20 sort:\n  - property: due\n    order: descending\n  - title\n\
             \x20 show: [owner, due]\n",
        );
        assert_eq!(read.warnings, Vec::<String>::new());
        let view = &read.views[0];
        assert_eq!(view.name, "Board");
        assert_eq!(view.layout, ViewLayout::Kanban);
        assert_eq!(view.group.as_deref(), Some("owner"));
        let conditions: Vec<_> = view.filters.iter().map(|f| f.condition.clone()).collect();
        assert_eq!(
            conditions,
            [
                Condition::IsNot("archived".into()),
                Condition::Before("2027-01-01".into()),
                Condition::Unchecked,
                Condition::IsNotEmpty,
            ]
        );
        assert_eq!(
            view.sorts,
            [
                ViewSort {
                    property: "due".into(),
                    descending: true
                },
                ViewSort {
                    property: "title".into(),
                    descending: false
                },
            ]
        );
        assert_eq!(
            view.show.as_deref(),
            Some(&["owner".to_owned(), "due".to_owned()][..])
        );
    }

    #[test]
    fn written_views_read_back_the_same() {
        let views = vec![
            SavedView {
                name: "All".into(),
                ..SavedView::default()
            },
            SavedView {
                name: "Soon: yes".into(),
                layout: ViewLayout::List,
                filters: vec![
                    ViewFilter {
                        property: "due".into(),
                        condition: Condition::After("2026-12-01".into()),
                    },
                    ViewFilter {
                        property: "points".into(),
                        condition: Condition::Is("3".into()),
                    },
                    ViewFilter {
                        property: "flag".into(),
                        condition: Condition::Checked,
                    },
                    ViewFilter {
                        property: "owner".into(),
                        condition: Condition::IsEmpty,
                    },
                    ViewFilter {
                        property: "tags".into(),
                        condition: Condition::Contains("true".into()),
                    },
                ],
                sorts: vec![ViewSort {
                    property: "status".into(),
                    descending: false,
                }],
                show: Some(vec![]),
                group: Some("status".into()),
                date: None,
            },
            SavedView {
                name: "Dates".into(),
                layout: ViewLayout::Calendar,
                group: Some("Priority".into()),
                date: Some("due".into()),
                ..SavedView::default()
            },
        ];
        let text = views_yaml(&views, &[]);
        assert!(text.starts_with("# Saved views"));
        assert!(!text.contains("properties:"));
        let read = read(&text);
        assert_eq!(read.warnings, Vec::<String>::new());
        assert_eq!(read.views, views);
    }

    #[test]
    fn an_older_calendar_reads_its_date_property_from_group() {
        let read = read(
            "views:\n\
             - name: Dates\n  layout: calendar\n  group: due\n\
             - name: Board\n  layout: kanban\n  group: owner\n\
             - name: Both\n  layout: calendar\n  group: owner\n  date: due\n",
        );
        assert_eq!(read.warnings, Vec::<String>::new());
        let keys: Vec<_> = read
            .views
            .iter()
            .map(|view| (view.group.as_deref(), view.date.as_deref()))
            .collect();
        assert_eq!(
            keys,
            [
                (None, Some("due")),
                (Some("owner"), None),
                (Some("owner"), Some("due")),
            ]
        );
    }

    #[test]
    fn a_file_or_list_that_cant_be_read_is_damaged_and_a_bad_part_isnt() {
        for text in ["views: [oops\n", "views: 3\n", "views: []\nproperties: 3\n"] {
            assert!(read(text).damaged, "for {text:?}");
        }
        for text in [
            "views:\n- name: A\n  colour: red\n",
            "properties:\n- 7\n",
            "",
        ] {
            assert!(!read(text).damaged, "for {text:?}");
        }
    }

    #[test]
    fn properties_are_written_and_read_beside_the_views() {
        use crate::notes::property_defs::PropertyKind;
        let properties = vec![
            PropertyDef {
                name: "Priority".into(),
                kind: PropertyKind::Select,
                choices: vec!["Low".into(), "High".into()],
            },
            PropertyDef {
                name: "Estimate".into(),
                kind: PropertyKind::Number,
                choices: Vec::new(),
            },
        ];
        let text = views_yaml(&[], &properties);
        assert!(text.contains("views: []"), "{text}");
        let read = read(&text);
        assert_eq!(read.warnings, Vec::<String>::new());
        assert_eq!((read.views.len(), read.properties), (0, properties));
    }

    #[test]
    fn a_file_of_properties_alone_reads_without_a_warning() {
        let read = read("properties:\n- name: Done\n  type: checkbox\n");
        assert_eq!(read.warnings, Vec::<String>::new());
        assert_eq!(read.properties[0].name, "Done");
        // A broken views list still warns, and keeps the properties.
        let read = read_views("views: 3\nproperties:\n- name: Done\n", FILE);
        assert_eq!((read.warnings.len(), read.properties.len()), (1, 1));
    }

    #[test]
    fn an_empty_file_has_no_views_and_no_warning() {
        assert_eq!(read("  \n"), ViewsFile::default());
    }

    #[test]
    fn broken_yaml_warns_with_its_line_and_has_no_views() {
        let read = read("views:\n  - name: [unclosed\n");
        assert!(read.views.is_empty());
        assert_eq!(read.warnings.len(), 1);
        assert!(read.warnings[0].starts_with("projects.views.yaml isn’t valid YAML (line"));
    }

    #[test]
    fn a_file_without_a_views_list_warns() {
        for text in ["- a\n- b\n", "views: 3\n", "other: 1\n"] {
            let read = read(text);
            assert!(read.views.is_empty(), "for {text:?}");
            assert_eq!(read.warnings.len(), 1, "for {text:?}");
        }
    }

    #[test]
    fn unknown_keys_and_bad_parts_are_left_out_with_a_warning_each() {
        let read = read(
            "views:\n\
             - name: A\n  layout: timeline\n  colour: red\n  filter:\n\
             \x20 - property: due\n    before: soon\n\
             \x20 - property: done\n    checked: maybe\n\
             \x20 - property: x\n    is: 1\n    contains: 2\n\
             \x20 - is: 3\n\
             \x20 - property: owner\n    is: Ann\n\
             \x20 sort:\n  - property: n\n    order: sideways\n\
             - 7\n\
             - layout: list\n\
             extra: 1\n",
        );
        let a = &read.views[0];
        assert_eq!(a.layout, ViewLayout::Table);
        assert_eq!(
            a.filters,
            [ViewFilter {
                property: "owner".into(),
                condition: Condition::Is("Ann".into()),
            }]
        );
        assert!(!a.sorts[0].descending);
        assert_eq!(read.views[1].name, "View 3");
        assert_eq!(read.views[1].layout, ViewLayout::List);
        // extra, colour, timeline, before, checked, two conditions, no property, the order,
        // the 7, and the missing name.
        assert_eq!(read.warnings.len(), 10, "{:#?}", read.warnings);
        assert!(
            read.warnings
                .iter()
                .any(|w| w.contains("“colour” isn’t something CortexMD knows"))
        );
    }

    #[test]
    fn a_repeated_name_is_numbered() {
        let read = read("views:\n- name: Board\n- name: board\n");
        assert_eq!(read.views[1].name, "board 2");
        assert_eq!(read.warnings.len(), 1);
    }

    #[test]
    fn views_need_names_of_their_own_to_be_saved() {
        let named = |name: &str| SavedView {
            name: name.into(),
            ..SavedView::default()
        };
        assert_eq!(views_problem(&[named("A"), named("B")]), None);
        assert_eq!(views_problem(&[named(" ")]), Some("Give the view a name."));
        assert_eq!(
            views_problem(&[named("A"), named("a ")]),
            Some("Another view already has that name.")
        );
    }
}
