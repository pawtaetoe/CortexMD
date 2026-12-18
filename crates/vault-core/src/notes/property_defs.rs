// A folder's own properties (docs/01 §1, Saved Views): each one's name, which is also the
// frontmatter key its sub-pages use, its type, and a select's choices. They live under
// `properties:` in the page's views file, beside its saved views.

use serde_norway::{Mapping, Value};

use crate::notes::views::SavedView;

// Keys the app already gives a meaning, which a folder's own property can't take.
const BUILT_IN: [&str; 16] = [
    "title",
    "type",
    "status",
    "author",
    "write_policy",
    "review_mode",
    "tags",
    "icon",
    "cover",
    "id",
    "date",
    "end",
    "time",
    "end_time",
    "color",
    "calendar",
];

// A property's keys as the file spells them.
const NAME: &str = "name";
const TYPE: &str = "type";
const CHOICES: &str = "choices";
const KEYS: [&str; 3] = [NAME, TYPE, CHOICES];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PropertyKind {
    #[default]
    Text,
    Number,
    Select,
    MultiSelect,
    Date,
    Checkbox,
    Url,
}

impl PropertyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PropertyKind::Text => "text",
            PropertyKind::Number => "number",
            PropertyKind::Select => "select",
            PropertyKind::MultiSelect => "multi-select",
            PropertyKind::Date => "date",
            PropertyKind::Checkbox => "checkbox",
            PropertyKind::Url => "url",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "text" => Some(PropertyKind::Text),
            "number" => Some(PropertyKind::Number),
            "select" => Some(PropertyKind::Select),
            "multi-select" | "multiselect" | "multi_select" => Some(PropertyKind::MultiSelect),
            "date" => Some(PropertyKind::Date),
            "checkbox" => Some(PropertyKind::Checkbox),
            "url" => Some(PropertyKind::Url),
            _ => None,
        }
    }

    fn has_choices(self) -> bool {
        matches!(self, PropertyKind::Select | PropertyKind::MultiSelect)
    }
}

// One property; `choices` only for a select or multi-select, in the order they show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PropertyDef {
    pub name: String,
    pub kind: PropertyKind,
    pub choices: Vec<String>,
}

pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

pub fn is_built_in(name: &str) -> bool {
    BUILT_IN.iter().any(|known| same_name(known, name))
}

// Why `name` can't name a property beside `others`, if it can't.
pub fn name_problem(name: &str, others: &[PropertyDef]) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give the property a name.");
    }
    if name.contains(['\n', '\r']) {
        return Some("A property’s name fits on one line.");
    }
    if is_built_in(name) {
        return Some("CortexMD already has a property by that name. Pick another name.");
    }
    if others.iter().any(|other| same_name(&other.name, name)) {
        return Some("Another property already has that name.");
    }
    None
}

// Why `properties` can't be saved, if they can't: each needs a name of its own.
pub fn properties_problem(properties: &[PropertyDef]) -> Option<&'static str> {
    properties
        .iter()
        .enumerate()
        .find_map(|(at, property)| name_problem(&property.name, &properties[..at]))
}

// The properties under `properties:`, read leniently: what can't be read is left out with a
// warning, and an unknown type reads as text.
pub(crate) fn read_properties(value: &Value, warn: &mut impl FnMut(String)) -> Vec<PropertyDef> {
    let Some(items) = value.as_sequence() else {
        if !value.is_null() {
            warn("“properties” isn’t a list, so no property can be read.".into());
        }
        return Vec::new();
    };
    let mut read: Vec<PropertyDef> = Vec::new();
    for (at, item) in items.iter().enumerate() {
        let Some(fields) = item.as_mapping() else {
            warn(format!(
                "property {} isn’t a set of keys, so it is left out.",
                at + 1
            ));
            continue;
        };
        let Some(property) = read_property(fields, at, warn) else {
            continue;
        };
        if let Some(problem) = name_problem(&property.name, &read) {
            warn(format!(
                "the property “{}” is left out: {problem}",
                property.name
            ));
            continue;
        }
        read.push(property);
    }
    read
}

fn read_property(
    fields: &Mapping,
    at: usize,
    warn: &mut impl FnMut(String),
) -> Option<PropertyDef> {
    let Some(name) = fields
        .get(NAME)
        .and_then(scalar_text)
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
    else {
        warn(format!(
            "property {} has no name, so it is left out.",
            at + 1
        ));
        return None;
    };
    for key in fields.keys() {
        if !key.as_str().is_some_and(|key| KEYS.contains(&key)) {
            warn(format!(
                "in the property “{name}”, a key isn’t something CortexMD knows, so it is left out."
            ));
        }
    }
    let kind = match fields.get(TYPE) {
        None => PropertyKind::Text,
        Some(kind) => match scalar_text(kind).as_deref().and_then(PropertyKind::parse) {
            Some(kind) => kind,
            None => {
                warn(format!(
                    "the property “{name}” has a type CortexMD doesn’t know, so it shows as text."
                ));
                PropertyKind::Text
            }
        },
    };
    let mut choices: Vec<String> = Vec::new();
    if let Some(listed) = fields.get(CHOICES) {
        let items = match listed {
            Value::Sequence(items) => items.as_slice(),
            _ => std::slice::from_ref(listed),
        };
        for item in items {
            match scalar_text(item).map(|choice| choice.trim().to_owned()) {
                Some(choice) if !choice.is_empty() => {
                    if !choices.iter().any(|known| same_name(known, &choice)) {
                        choices.push(choice);
                    }
                }
                _ => warn(format!(
                    "a choice of “{name}” isn’t a word, so it is left out."
                )),
            }
        }
    }
    if !kind.has_choices() {
        choices.clear();
    }
    Some(PropertyDef {
        name,
        kind,
        choices,
    })
}

// The properties as the file writes them.
pub(crate) fn properties_value(properties: &[PropertyDef]) -> Value {
    let items = properties
        .iter()
        .map(|property| {
            let mut fields = Mapping::new();
            fields.insert(NAME.into(), property.name.clone().into());
            fields.insert(TYPE.into(), property.kind.as_str().into());
            if property.kind.has_choices() {
                let choices = property
                    .choices
                    .iter()
                    .map(|choice| Value::from(choice.clone()))
                    .collect();
                fields.insert(CHOICES.into(), Value::Sequence(choices));
            }
            Value::Mapping(fields)
        })
        .collect();
    Value::Sequence(items)
}

// Every mention of property `from` in `views` (filters, sorts, shown, group, date) renamed `to`.
pub(crate) fn rename_in_views(views: &mut [SavedView], from: &str, to: &str) {
    let rename = |key: &mut String| {
        if key == from {
            to.clone_into(key);
        }
    };
    for view in views {
        view.filters
            .iter_mut()
            .for_each(|filter| rename(&mut filter.property));
        view.sorts
            .iter_mut()
            .for_each(|sort| rename(&mut sort.property));
        view.show.iter_mut().flatten().for_each(rename);
        view.group.iter_mut().for_each(rename);
        view.date.iter_mut().for_each(rename);
    }
}

// `views` without any mention of property `name`.
pub(crate) fn drop_from_views(views: &mut [SavedView], name: &str) {
    for view in views {
        view.filters.retain(|filter| filter.property != name);
        view.sorts.retain(|sort| sort.property != name);
        if let Some(show) = &mut view.show {
            show.retain(|key| key != name);
        }
        for key in [&mut view.group, &mut view.date] {
            if key.as_deref() == Some(name) {
                *key = None;
            }
        }
    }
}

// Puts back in `views` the mentions of property `name` that `before` had, each view by its
// name and each mention near its old place; whatever else changed since stays as it is now.
pub(crate) fn restore_in_views(views: &mut [SavedView], before: &[SavedView], name: &str) {
    for view in views {
        let Some(was) = before.iter().find(|was| was.name == view.name) else {
            continue;
        };
        for (at, filter) in was.filters.iter().enumerate() {
            if filter.property == name {
                view.filters
                    .insert(at.min(view.filters.len()), filter.clone());
            }
        }
        for (at, sort) in was.sorts.iter().enumerate() {
            if sort.property == name && !view.sorts.iter().any(|sort| sort.property == name) {
                view.sorts.insert(at.min(view.sorts.len()), sort.clone());
            }
        }
        if let (Some(show), Some(was_shown)) = (&mut view.show, &was.show) {
            let at = was_shown.iter().position(|key| key == name);
            if let Some(at) = at.filter(|_| !show.iter().any(|key| key == name)) {
                show.insert(at.min(show.len()), name.to_owned());
            }
        }
        for (key, was_key) in [(&mut view.group, &was.group), (&mut view.date, &was.date)] {
            if key.is_none() && was_key.as_deref() == Some(name) {
                *key = Some(name.to_owned());
            }
        }
    }
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::views::{Condition, ViewFilter, ViewSort};

    fn read(yaml: &str) -> (Vec<PropertyDef>, Vec<String>) {
        let value: Value = serde_norway::from_str(yaml).unwrap();
        let mut warnings = Vec::new();
        let read = read_properties(&value, &mut |words| warnings.push(words));
        (read, warnings)
    }

    #[test]
    fn every_type_reads_back_as_written() {
        let properties: Vec<PropertyDef> = [
            PropertyKind::Text,
            PropertyKind::Number,
            PropertyKind::Select,
            PropertyKind::MultiSelect,
            PropertyKind::Date,
            PropertyKind::Checkbox,
            PropertyKind::Url,
        ]
        .into_iter()
        .enumerate()
        .map(|(at, kind)| PropertyDef {
            name: format!("Field {at}"),
            kind,
            choices: if kind.has_choices() {
                vec!["Low".into(), "High: now".into()]
            } else {
                Vec::new()
            },
        })
        .collect();
        let yaml = serde_norway::to_string(&properties_value(&properties)).unwrap();
        let (back, warnings) = read(&yaml);
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(back, properties);
    }

    #[test]
    fn a_hand_written_list_reads_leniently() {
        let (read, warnings) = read(
            "- name: Priority\n  type: Select\n  choices: [Low, low, 3, '']\n\
             - name: Owner\n\
             - name: Size\n  type: huge\n  colour: red\n\
             - name: status\n  type: text\n\
             - name: priority\n\
             - 7\n\
             - type: number\n\
             - name: Done\n  type: checkbox\n  choices: [yes]\n",
        );
        let kinds: Vec<_> = read.iter().map(|p| (p.name.as_str(), p.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("Priority", PropertyKind::Select),
                ("Owner", PropertyKind::Text),
                ("Size", PropertyKind::Text),
                ("Done", PropertyKind::Checkbox),
            ]
        );
        assert_eq!(read[0].choices, ["Low", "3"]);
        assert!(read[3].choices.is_empty());
        // The blank choice, the unknown type, colour, status, the second priority, the 7 and
        // the missing name.
        assert_eq!(warnings.len(), 7, "{warnings:#?}");
    }

    #[test]
    fn names_must_be_new_and_not_the_apps_own() {
        let priority = PropertyDef {
            name: "Priority".into(),
            ..PropertyDef::default()
        };
        assert_eq!(
            name_problem("Effort", std::slice::from_ref(&priority)),
            None
        );
        assert!(name_problem(" ", &[]).is_some());
        assert!(name_problem("Status", &[]).is_some());
        assert!(name_problem("END_TIME", &[]).is_some());
        assert!(name_problem("priority ", std::slice::from_ref(&priority)).is_some());
        assert_eq!(
            properties_problem(&[priority.clone(), priority]),
            Some("Another property already has that name.")
        );
    }

    #[test]
    fn views_follow_a_rename_and_forget_a_deleted_property() {
        let mut views = vec![SavedView {
            name: "Board".into(),
            filters: vec![
                ViewFilter {
                    property: "Priority".into(),
                    condition: Condition::Is("High".into()),
                },
                ViewFilter {
                    property: "status".into(),
                    condition: Condition::IsNotEmpty,
                },
            ],
            sorts: vec![ViewSort {
                property: "Priority".into(),
                descending: false,
            }],
            show: Some(vec!["Priority".into(), "date".into()]),
            group: Some("Priority".into()),
            date: Some("Priority".into()),
            ..SavedView::default()
        }];
        rename_in_views(&mut views, "Priority", "Urgency");
        let view = &views[0];
        assert_eq!(view.filters[0].property, "Urgency");
        assert_eq!(view.sorts[0].property, "Urgency");
        assert_eq!(
            view.show.as_deref(),
            Some(&["Urgency".into(), "date".into()][..])
        );
        assert_eq!(view.group.as_deref(), Some("Urgency"));
        assert_eq!(view.date.as_deref(), Some("Urgency"));

        drop_from_views(&mut views, "Urgency");
        let view = &views[0];
        assert_eq!(view.filters.len(), 1);
        assert!(view.sorts.is_empty());
        assert_eq!(view.show.as_deref(), Some(&["date".into()][..]));
        assert_eq!((&view.group, &view.date), (&None, &None));
    }

    #[test]
    fn a_restore_puts_back_one_propertys_mentions_and_keeps_later_changes() {
        let filter = |property: &str| ViewFilter {
            property: property.into(),
            condition: Condition::IsNotEmpty,
        };
        let before = vec![SavedView {
            name: "Board".into(),
            filters: vec![filter("A"), filter("B"), filter("status")],
            show: Some(vec!["A".into(), "B".into()]),
            group: Some("A".into()),
            ..SavedView::default()
        }];
        // A and B were deleted, then a filter on owner was added.
        let mut views = before.clone();
        drop_from_views(&mut views, "A");
        drop_from_views(&mut views, "B");
        views[0].filters.push(filter("owner"));

        restore_in_views(&mut views, &before, "A");
        let view = &views[0];
        let filtered: Vec<_> = view.filters.iter().map(|f| f.property.as_str()).collect();
        assert_eq!(filtered, ["A", "status", "owner"]);
        assert_eq!(view.show.as_deref(), Some(&["A".into()][..]));
        assert_eq!(view.group.as_deref(), Some("A"));
    }
}
